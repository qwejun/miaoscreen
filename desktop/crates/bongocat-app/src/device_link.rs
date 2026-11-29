//! The product's side of the round panel page.
//!
//! The page lives in `bongocat-ui`, which knows nothing about the publisher. This
//! module is the adapter: it turns the page's strip settings into protocol
//! messages, keeps them on disk, and forwards the panel's snapshots back.
//!
//! The file is deliberately small and outside the settings service. The strip is
//! a property of this fork's one device, not of the shared settings schema, and
//! keeping it here means a future upstream merge has nothing to reconcile.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bongocat_audio::MotionAudioSink;
use bongocat_magneo::protocol::{Align, Font, Overlay, OverlayLine, Rows, Weight};
use bongocat_magneo::MagneoHandle;
use bongocat_plugin_service::StatusTextConsumer;
use bongocat_runtime::{RuntimeClient, RuntimeCommand};
use bongocat_ui::{
    BannerFont, BannerHot, BannerPools, BannerRows, BannerStyle, DeviceLink, DeviceLinkMode,
    DeviceLinkProblem, DeviceLinkState, DeviceOverlayConfig,
    LiveLink,
};
use gpui_kit::App;
use serde::{Deserialize, Serialize};

use crate::usb_link;

/// How often the cable path checks that its reverse tunnel is still open.
///
/// The check is one `adb devices` plus one `adb reverse`, and it only runs while
/// the panel is not connected — a connected panel needs nothing from here.
const CABLE_CHECK_INTERVAL: Duration = Duration::from_secs(4);

/// The shortest gap between two attempts to start the panel's app.
const CABLE_LAUNCH_INTERVAL: Duration = Duration::from_secs(30);

/// How long the panel is given to dial a tunnel that has just been opened.
///
/// The panel retries its own address every three quarters of a second, so a
/// tunnel that is genuinely usable reconnects on its own well inside this. The
/// wait is what keeps the fallback below from launching over the top of a panel
/// that was already about to reconnect.
const CABLE_PANEL_GRACE: Duration = Duration::from_secs(8);

/// How often the trending-banner worker looks at its two clocks.
///
/// This is a polling granularity, not a cadence: it decides how late the worker
/// can be when the person drags the interval down to three seconds. The two
/// real intervals are the stored rotation step and `HOT_REFRESH`.
const HOT_CHECK: Duration = Duration::from_millis(500);

/// How often the list itself is re-fetched.
///
/// The worker advances one title per rotation step from whatever it last
/// fetched, so this only decides how stale the ranking is allowed to get. Three
/// minutes is under the polling interval of the mirrors themselves — asking
/// faster would return the same list, and the rotation already makes the line
/// move.
const HOT_REFRESH: Duration = Duration::from_secs(180);

/// The strip layout this build writes: band height and line positions as of the
/// clock card in the upper-left corner. Bumped when the geometry changes so an
/// older file can be told apart from one a person tuned by hand.
///
/// Revision 2 moved the clock from the bottom bar to the top of the picture,
/// which is not a height a person could have chosen — the band stopped being a
/// bar. Revision 3 kept that height and put the clock and the date on a card,
/// which shortened the date template. A file from an earlier revision therefore
/// keeps its height and its text only if those were never one of the defaults.
const STRIP_LAYOUT: u32 = 3;

/// The band heights and the date template previous builds wrote as their own
/// defaults.
const PREVIOUS_DEFAULT_BANDS: [u32; 3] = [160, 200, 800];
const LEGACY_DATE_TEMPLATE: &str = "{yyyy}-{MM}-{dd} {W}";

/// The sizes the banner may be set to, in pixels on the panel.
///
/// Below the lower bound the line stops being legible from arm's length; above
/// the upper one a six-character slogan runs into the chord at the height it
/// sits at. Both ends are the panel's limits rather than a preference, so the
/// page offers the range and the reader never has to guess.
const BANNER_SIZE_RANGE: (u16, u16) = (16, 44);

/// The seconds one trending title may stay on the panel, and the bounds the
/// page offers for it.
///
/// Three seconds is the floor because a shorter glance is not reading; two
/// minutes is the ceiling because a list that changes twice an hour is
/// indistinguishable from a still line. Anything outside is clamped rather than
/// rejected — a hand-edited file is not a reason to refuse to start.
const BANNER_HOT_INTERVAL_RANGE: (u16, u16) = (3, 120);

/// The size and place the "low" style pins the banner to, in panel pixels.
///
/// Chosen from the mock-up round: small enough to read as part of the scene,
/// low enough to sit under the cat's paws, still inside the chord so the text
/// never meets the bezel.
const LOW_BANNER_SIZE: u16 = 22;
const LOW_BANNER_CENTER_Y: f32 = 748.0;

/// Where a plugin's status label sits when the panel has one to show, and how
/// large it is drawn.
///
/// Level with the clock card, on the opposite side: at the very top the chord is
/// narrow, so a right-aligned line there hangs in the empty black above the cat
/// with nothing to belong to. One card's height lower — the card sits at 158 and
/// is 106 tall — the label reads as its right-hand neighbour, and the chord at
/// that height still carries two characters at a size that reads from arm's
/// length.
const STATUS_LINE_SIZE: u16 = 28;
const STATUS_LINE_CENTER_Y: f32 = 211.0;
const STATUS_LINE_COLOR: u32 = 0xFFF2_F4F7;

/// The label's colour while the case lock is on.
///
/// The strip has room for one character and a colour, not for a word: a second
/// character beside the method reads as part of its name — "五 大" is read as
/// "五大" before anyone parses the space — and an extra line would push the
/// design the panel was drawn around. Red is the one signal that costs no width
/// and survives being read at arm's length, and it is unmistakable against the
/// white the label normally wears.
const STATUS_LOCKED_COLOR: u32 = 0xFFFF_3B30;

/// How often the status line is re-read from the plugin service.
///
/// The service publishes on its own 50 ms loop and only when the label changed,
/// so this is a poll of a latest-value slot rather than a second cadence: a
/// switch of input method reaches the panel within this period, and an idle
/// desktop costs one lock every half second.
const STATUS_CHECK: Duration = Duration::from_millis(500);

/// The publisher as the model's audio destination.
///
/// The panel has the speaker the user is looking at, so the clips travel with the
/// model and the play command travels as an index. Nothing is decoded on this
/// side: the file bytes go over the wire as they are and the panel's own player
/// takes them, which is what lets an unsupported format fail there once rather
/// than decode here into something the wire would refuse.
pub(crate) struct DeviceAudioSink {
    handle: MagneoHandle,
}

impl DeviceAudioSink {
    pub(crate) fn new(handle: MagneoHandle) -> Arc<dyn MotionAudioSink> {
        Arc::new(Self { handle })
    }
}

impl MotionAudioSink for DeviceAudioSink {
    fn set_library(&self, clips: Vec<(u32, Vec<u8>)>) -> usize {
        let offered = clips.len();
        self.handle.set_audio_library(clips);
        offered
    }

    fn play(&self, id: u32, volume: f32) {
        self.handle.play_audio(id, volume);
    }

    fn stop(&self) {
        self.handle.stop_audio();
    }
}

/// The strip as it is stored on disk.
///
/// A separate shape from the UI's config so the on-disk format is owned here: a
/// field the page adds later cannot break an older file, and the defaults below
/// apply only when the file is missing or unreadable.
#[derive(Debug, Default, Serialize, Deserialize)]
struct StoredConfig {
    enabled: Option<bool>,
    band_px: Option<u32>,
    clock: Option<String>,
    date: Option<String>,
    banner: Option<String>,
    /// Whether the banner comes from the list rather than from `banner`.
    banner_random: Option<bool>,
    /// Point size and face of the banner. Absent means the defaults this
    /// program writes, which are the ones the layout was drawn around.
    banner_size: Option<u16>,
    banner_font: Option<String>,
    /// How willing the panel should be to break the banner into rows.
    banner_rows: Option<String>,
    /// How the banner is dressed. Absent means plain text, which is what every
    /// build before this one drew.
    banner_style: Option<String>,
    /// Which sentence pools are in rotation. Absent means all of them.
    banner_pools: Option<BannerPools>,
    /// The person's own sentences, one per `；`. Absent means none.
    banner_custom: Option<String>,
    /// Where a trending-topic banner comes from; `off` or a source id. Absent
    /// means `off`, which is what every file written before the source existed
    /// has to keep meaning.
    banner_hot: Option<String>,
    /// Seconds one trending title stays on the panel. Absent means the default
    /// step, which is what a file written before the setting existed asked for
    /// by doing nothing.
    banner_hot_interval: Option<u16>,
    /// `wireless` or `wired`. Absent means the network, which needs no cable.
    link: Option<String>,
    /// Layout revision of the strip. Absent means the file was written before
    /// the strip gained its fade, whose band was shorter and whose text was
    /// smaller; that file is upgraded on read rather than left with a geometry
    /// the panel no longer draws.
    strip_layout: Option<u32>,
    /// Where `adb` lives when it is not on the PATH. Kept in the file because
    /// the alternative is asking a person to set an environment variable for a
    /// program they double-click.
    adb: Option<String>,
    /// The picture behind the cat, if the person chose one. Absent means the
    /// panel keeps its own background, which is what every file written before
    /// the setting existed asked for.
    background: Option<String>,
}

impl StoredConfig {
    fn into_config(self) -> DeviceOverlayConfig {
        let defaults = DeviceOverlayConfig::default();
        // A file written before the current layout carries the height that was
        // the default when it was written — the person did not pick it. Those
        // heights are replaced so the layer reaches the top of the picture;
        // every other height is a choice and is kept.
        let legacy = self.strip_layout.map_or(true, |layout| layout < STRIP_LAYOUT);
        let band_px = match self.band_px {
            Some(px) if legacy && PREVIOUS_DEFAULT_BANDS.contains(&px) => defaults.band_px,
            Some(px) => px,
            None => defaults.band_px,
        };
        // The same reasoning for the date: revision 3 moved it onto the clock
        // card, where a full `2026-10-28 周三` no longer fits. Only the template
        // this program used to write is replaced; anything a person typed is
        // theirs and stays.
        let date = match self.date {
            Some(text) if legacy && text == LEGACY_DATE_TEMPLATE => defaults.date,
            Some(text) => text,
            None => defaults.date,
        };
        DeviceOverlayConfig {
            enabled: self.enabled.unwrap_or(defaults.enabled),
            band_px,
            clock: self.clock.unwrap_or(defaults.clock),
            date,
            banner: self.banner.unwrap_or(defaults.banner),
            banner_random: self.banner_random.unwrap_or(defaults.banner_random),
            // Out-of-range sizes from a hand-edited file are clamped rather
            // than rejected: the strip is a decoration, and refusing to start
            // over a number is worse than drawing it at the nearest size that
            // fits the chord.
            banner_size: self
                .banner_size
                .map(|size| size.clamp(BANNER_SIZE_RANGE.0, BANNER_SIZE_RANGE.1))
                .unwrap_or(defaults.banner_size),
            banner_font: self
                .banner_font
                .as_deref()
                .and_then(BannerFont::from_id)
                .unwrap_or(defaults.banner_font),
            banner_rows: self
                .banner_rows
                .as_deref()
                .and_then(BannerRows::from_id)
                .unwrap_or(defaults.banner_rows),
            banner_style: self
                .banner_style
                .as_deref()
                .and_then(BannerStyle::from_id)
                .unwrap_or(defaults.banner_style),
            banner_pools: self.banner_pools.unwrap_or(defaults.banner_pools),
            banner_custom: self.banner_custom.unwrap_or(defaults.banner_custom),
            banner_hot: BannerHot::from_id(self.banner_hot.as_deref().unwrap_or_default()),
            banner_hot_interval: self
                .banner_hot_interval
                .map(|secs| {
                    secs.clamp(BANNER_HOT_INTERVAL_RANGE.0, BANNER_HOT_INTERVAL_RANGE.1)
                })
                .unwrap_or(defaults.banner_hot_interval),
            // A stored path that no longer names a file is kept rather than
            // dropped: the model reports that it could not read the picture and
            // the page still shows what the person chose, which is what lets
            // them point at a new one instead of wondering where it went.
            background: self.background.map(std::path::PathBuf::from),
        }
    }

    fn from_config(config: &DeviceOverlayConfig) -> Self {
        Self {
            enabled: Some(config.enabled),
            band_px: Some(config.band_px),
            clock: Some(config.clock.clone()),
            date: Some(config.date.clone()),
            banner: Some(config.banner.clone()),
            banner_random: Some(config.banner_random),
            banner_size: Some(config.banner_size),
            banner_font: Some(config.banner_font.id().to_owned()),
            banner_rows: Some(config.banner_rows.id().to_owned()),
            banner_style: Some(config.banner_style.id().to_owned()),
            banner_pools: Some(config.banner_pools),
            banner_custom: Some(config.banner_custom.clone()),
            banner_hot: Some(config.banner_hot.id().to_owned()),
            banner_hot_interval: Some(config.banner_hot_interval),
            background: config
                .background
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            link: None,
            strip_layout: Some(STRIP_LAYOUT),
            adb: None,
        }
    }
}

pub(crate) struct ProductDeviceLink {
    /// What the publisher is listening on, kept for the case where this
    /// machine's own address cannot be worked out and the page has to show
    /// something.
    bind: String,
    port: u16,
    handle: MagneoHandle,
    /// Where the background change goes.
    ///
    /// The picture is part of the model's resources rather than of the strip, so
    /// this link is only the messenger: the runtime is what re-stages the cat
    /// with the new picture, and it is the only thing that knows the canvas the
    /// picture has to fit.
    runtime: RuntimeClient,
    config: Mutex<DeviceOverlayConfig>,
    mode: Arc<Mutex<DeviceLinkMode>>,
    /// Why the cable path cannot work, or `None` while it can. Shared with the
    /// worker that switches paths, so the page reads the result of a switch it
    /// did not wait for.
    problem: Arc<Mutex<Option<DeviceLinkProblem>>>,
    /// Resolved once at startup: the answer cannot change without a restart, and
    /// looking for `adb` means running it.
    adb: Option<PathBuf>,
    /// What the settings file said, so a switch rewrites the path it was given
    /// rather than the resolved one.
    adb_configured: Option<String>,
    path: Option<PathBuf>,
    /// The trending line currently on the panel, if the banner is a hot list.
    ///
    /// Held here rather than in the config because it is not a preference: it
    /// changes while nobody is looking, and writing every refresh to disk would
    /// rewrite the file under the person's edits.
    hot_line: Mutex<Option<String>>,
    /// Where the current plugin status label comes from, when a plugin service
    /// is running at all.
    ///
    /// The panel cannot draw a plugin's panel — it receives text lines and draws
    /// them itself — so this is the one thing from that panel that reaches it:
    /// the label the plugin publishes next to its icon, which for the input
    /// source plugin is the name of the input method in use.
    status_source: Option<StatusTextConsumer>,
    /// The label currently on the panel, so a repaint of the strip carries it
    /// and a worker pass that changed nothing does not.
    status_line: Mutex<Option<String>>,
    /// Whether Caps Lock was on at the last read.
    ///
    /// The plugin reports the input method and nothing about the keyboard, so
    /// the case lock is read here and drawn beside the label. Held as the last
    /// value seen rather than as part of the label so a lock toggled while the
    /// method stays the same still reaches the glass.
    caps_lock: AtomicBool,
}

impl ProductDeviceLink {
    /// Where the strip settings live.
    ///
    /// Next to the product's own config file, so a person looking for "where did
    /// my banner go" finds one directory rather than two.
    fn config_path() -> Option<PathBuf> {
        bongocat_config::platform_layout(bongocat_app::BUILD_ENVIRONMENT)
            .ok()
            .map(|layout| layout.root.join("device-screen.json"))
    }

    /// Loads the stored strip, installs the page's link, and pushes the strip to
    /// the panel immediately so a connecting device has it before its first frame.
    pub(crate) fn install(
        cx: &mut App,
        address: &str,
        handle: MagneoHandle,
        runtime: RuntimeClient,
        status_source: Option<StatusTextConsumer>,
    ) -> Arc<Self> {
        let path = Self::config_path();
        let mut stored = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<StoredConfig>(&text).ok())
            .unwrap_or_default();
        // Taken before the shape is consumed: `into_config` only cares about the
        // strip, and these two belong to the link.
        let link_id = stored.link.take();
        let adb_configured = stored.adb.take();
        let mode = DeviceLinkMode::from_id(link_id.as_deref().unwrap_or_default());
        let config = stored.into_config();
        let port = address
            .parse::<SocketAddr>()
            .map(|bound| bound.port())
            .unwrap_or(7391);

        let link = Arc::new(Self {
            bind: address.to_owned(),
            port,
            handle,
            runtime,
            config: Mutex::new(config.clone()),
            mode: Arc::new(Mutex::new(mode)),
            problem: Arc::new(Mutex::new(None)),
            adb: usb_link::locate(adb_configured.as_deref()),
            adb_configured,
            path,
            hot_line: Mutex::new(None),
            status_source,
            status_line: Mutex::new(None),
            caps_lock: AtomicBool::new(bongocat_platform::caps_lock_on()),
        });
        link.handle.set_overlay(Some(Arc::new(overlay_for(
            &config,
            None,
            None,
            link.caps_lock.load(Ordering::Relaxed),
        ))));
        // A headless run has no settings window to ask for snapshots, so the
        // environment can ask instead. This is how the snapshot channel is
        // verified without a person opening a page.
        if std::env::var_os("CATSCREEN_PREVIEW").is_some() {
            link.handle.set_preview_enabled(true);
        }
        // The picture outlives the process, so the runtime is told about it even
        // when nobody opens the page: a restart should come back with the same
        // background, not a bare panel until the next visit to the settings.
        link.push_background();
        bongocat_ui::install_device_link(cx, Arc::clone(&link) as Arc<dyn DeviceLink>);
        // Put the panel on the path the settings file asks for. A panel that is
        // already there answers within a restart and nothing happens; one that
        // is pointed somewhere else is moved, and one that is not running at all
        // is started.
        link.apply_mode();
        link.watch_cable();
        link.watch_hot_banner();
        link.watch_status_text();
        link
    }

    /// Keeps the banner fed while it is showing a trending list.
    ///
    /// A thread of its own because the fetch is a blocking request to a third
    /// party: the overlay push is a message to the panel's socket, so the panel
    /// keeps drawing whatever was last sent while this is between refreshes, and
    /// a source that is slow or down costs the line its freshness rather than
    /// the picture its frames.
    fn watch_hot_banner(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let spawned = std::thread::Builder::new()
            .name("hot-banner".to_owned())
            .spawn(move || {
                // The first fetch happens on the first check rather than here, so
                // a launch with the source off touches the network zero times.
                //
                // Three clocks, not one: the list is re-fetched every
                // `HOT_REFRESH`, the line advances once per the person's own
                // interval, and `HOT_CHECK` is only how promptly the worker
                // notices either. Driving everything from the fetch made the
                // panel show the top title for three minutes and then jump to
                // the second one — a playlist that looks stuck, not a playlist.
                let mut titles: Vec<String> = Vec::new();
                let mut cursor = 0usize;
                let mut last_fetch: Option<Instant> = None;
                let mut last_advance: Option<Instant> = None;
                loop {
                    std::thread::sleep(HOT_CHECK);
                    let Some(link) = weak.upgrade() else {
                        return;
                    };
                    if link.hot_source() == BannerHot::Off {
                        // Nothing to do: switching the source off already
                        // re-pushed the strip, so the typed banner is back.
                        // Dropping the list as well makes switching it back on
                        // start from the top instead of resuming mid-cycle days
                        // later.
                        titles.clear();
                        cursor = 0;
                        last_fetch = None;
                        last_advance = None;
                        continue;
                    }
                    if last_fetch.map_or(true, |at| at.elapsed() >= HOT_REFRESH) {
                        last_fetch = Some(Instant::now());
                        let fetched = crate::hot_banner::fetch_titles();
                        if !fetched.is_empty() {
                            // A new list starts at the top: the order is the
                            // ranking, so resuming at an old offset would drop
                            // the person into the middle of a shuffle. The
                            // discount also puts the first title up at once
                            // instead of after one more interval of the old
                            // line, which by then has been stale for minutes.
                            titles = fetched;
                            cursor = 0;
                            last_advance = None;
                        }
                    }
                    if titles.is_empty() {
                        // Nothing has been fetched yet, or the source has never
                        // answered. Keep whatever is on screen: an unreachable
                        // source is a stale line, not a blank one.
                        continue;
                    }
                    // Read every pass, so dragging the interval in the page
                    // takes effect on the next title instead of at the next
                    // restart.
                    if last_advance.map_or(true, |at| at.elapsed() >= link.hot_interval()) {
                        last_advance = Some(Instant::now());
                        // The rank travels with the title: a line lifted out of a
                        // list reads as a fragment without it. The number counts
                        // what the panel is actually showing rather than the
                        // source's own ranking, so a title dropped for being too
                        // long does not leave a hole in the sequence.
                        let rank = cursor % titles.len();
                        let line = format!("{}. {}", rank + 1, titles[rank]);
                        cursor = (cursor + 1) % titles.len();
                        link.publish_hot(line);
                    }
                }
            });
        if let Err(error) = spawned {
            // A missing banner thread is not worth refusing to start over, but it
            // must not be silent either: the setting would look broken.
            eprintln!("hot banner worker did not start: {error}");
        }
    }

    /// Keeps the plugin status label current on the panel.
    ///
    /// A thread of its own because the source is a lock the plugin worker
    /// publishes into on its own clock, and the strip only changes when the
    /// answer does: switching input method must reach the glass, but a machine
    /// where nothing is typed in must not repaint for a label that did not move.
    fn watch_status_text(self: &Arc<Self>) {
        let Some(source) = self.status_source.clone() else {
            return;
        };
        let weak = Arc::downgrade(self);
        let spawned = std::thread::Builder::new()
            .name("device-status".to_owned())
            .spawn(move || {
                loop {
                    std::thread::sleep(STATUS_CHECK);
                    let Some(link) = weak.upgrade() else {
                        return;
                    };
                    let incoming = source.latest().map(|text| text.to_string());
                    // Read on the same pass as the label so the badge and the
                    // name change together: the panel has no spinner, and a
                    // label that arrives a frame after its lock looks like the
                    // lock came from the method switch rather than from the key.
                    let caps = bongocat_platform::caps_lock_on();
                    let changed = {
                        let caps_moved = link.caps_lock.swap(caps, Ordering::Relaxed) != caps;
                        let mut stored = link
                            .status_line
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let label_moved = *stored != incoming;
                        *stored = incoming;
                        caps_moved || label_moved
                    };
                    if changed {
                        link.push_overlay();
                    }
                }
            });
        if let Err(error) = spawned {
            // Same reasoning as the banner thread: a missing label is a
            // decoration, not a reason to refuse to start, but silence would
            // make the plugin look broken.
            eprintln!("device status worker did not start: {error}");
        }
    }

    fn hot_source(&self) -> BannerHot {
        self.config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .banner_hot
    }

    /// How long the worker leaves one trending title up.
    ///
    /// Clamped on the way out rather than trusted: the field is a `u16` a person
    /// can type into, and both ends of the range have a meaning — a zero would
    /// spin the worker against the socket, and a huge number would look like the
    /// feature had stopped.
    fn hot_interval(&self) -> Duration {
        let secs = self
            .config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .banner_hot_interval;
        Duration::from_secs(u64::from(
            secs.clamp(BANNER_HOT_INTERVAL_RANGE.0, BANNER_HOT_INTERVAL_RANGE.1),
        ))
    }

    fn hot_line(&self) -> Option<String> {
        self.hot_line
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Puts one trending title on the panel without touching the stored config.
    fn publish_hot(&self, line: String) {
        *self
            .hot_line
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(line);
        self.push_overlay();
    }

    /// Re-sends the strip as it stands, including whatever the hot list and the
    /// plugin status hold.
    fn push_overlay(&self) {
        let config = self
            .config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let line = if config.banner_hot == BannerHot::Off {
            None
        } else {
            self.hot_line()
        };
        let status = self
            .status_line
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        self.handle.set_overlay(Some(Arc::new(overlay_for(
            &config,
            line.as_deref(),
            status.as_deref(),
            self.caps_lock.load(Ordering::Relaxed),
        ))));
    }

    /// Keeps the cable path working after the moment it was set up.
    ///
    /// The reverse tunnel is state held by the `adb` server, not by this
    /// program. That server is a separate process which exits when the cable is
    /// replugged, when the panel reboots, and when anything else on the machine
    /// restarts it — and every one of those takes the mapping with it. The
    /// panel then dials a loopback port that nothing answers on, and it will
    /// keep dialling it forever, because from its side the address is correct.
    ///
    /// Reopening the tunnel is one subprocess call, so the check is cheap enough
    /// to belong on a timer rather than on a person noticing.
    fn watch_cable(self: &Arc<Self>) {
        if self.adb.is_none() {
            return;
        }
        let link = Arc::downgrade(self);
        let _ = std::thread::Builder::new()
            .name("magneo-cable".to_owned())
            .spawn(move || {
                // When the current tunnel was opened, and when the fallback last
                // ran. Both are `None` while the panel is connected, so a link
                // that drops starts the sequence from the beginning.
                let mut tunnel_since: Option<Instant> = None;
                let mut launched_at: Option<Instant> = None;
                loop {
                    std::thread::sleep(CABLE_CHECK_INTERVAL);
                    let Some(link) = link.upgrade() else {
                        return;
                    };
                    if link.mode() != DeviceLinkMode::Wired {
                        continue;
                    }
                    if link.handle.is_connected() {
                        tunnel_since = None;
                        launched_at = None;
                        continue;
                    }
                    let Some(adb) = link.adb.as_deref() else {
                        return;
                    };
                    let failure = usb_link::prepare(adb, link.port).err();
                    let opened = failure.is_none();
                    // The check just ran against the cable. If the mode moved
                    // while it did, the answer belongs to a path the person has
                    // already left, so it is dropped rather than stored.
                    if link.mode() != DeviceLinkMode::Wired {
                        continue;
                    }
                    *link
                        .problem
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = failure;
                    if !opened {
                        // Nothing to wait for: no cable, or a server that will
                        // not take the mapping. The next tick tries again.
                        tunnel_since = None;
                        continue;
                    }
                    // A tunnel that opens onto nothing means the app on the panel
                    // is not running: the activity is what dials. The panel gets
                    // its grace period first, and a relaunch is only repeated on a
                    // slow clock — relaunching something that is already trying is
                    // not progress.
                    let since = *tunnel_since.get_or_insert_with(Instant::now);
                    if since.elapsed() < CABLE_PANEL_GRACE {
                        continue;
                    }
                    if launched_at.is_some_and(|at| at.elapsed() < CABLE_LAUNCH_INTERVAL) {
                        continue;
                    }
                    launched_at = Some(Instant::now());
                    let _ = usb_link::launch(adb, &format!("127.0.0.1:{}", link.port));
                }
            });
    }

    fn mode(&self) -> DeviceLinkMode {
        *self
            .mode
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The address the panel dials to reach this machine over the network.
    fn wireless_address(&self) -> String {
        match local_ipv4() {
            Some(ip) => format!("{ip}:{}", self.port),
            // Nothing here can be reached from another machine, but it is still
            // better on the page than a blank: it says the machine has no LAN
            // address, which is the actual problem.
            None => self.bind.clone(),
        }
    }

    fn persist(&self) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return;
        }
        let config = self
            .config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut stored = StoredConfig::from_config(&config);
        stored.link = Some(self.mode().id().to_owned());
        stored.adb = self.adb_configured.clone();
        let Ok(text) = serde_json::to_string_pretty(&stored) else {
            return;
        };
        // Write beside the target and rename: a crash mid-write must not leave a
        // half-written file that reads back as "no strip configured".
        let temporary = path.with_extension("json.tmp");
        if std::fs::write(&temporary, text).is_ok() {
            let _ = std::fs::rename(&temporary, path);
        }
    }

    /// Moves the panel onto the current path, off the main thread.
    ///
    /// Three steps, in this order because each one is the fallback for the one
    /// before it: open the tunnel if the cable is the path, ask the connected
    /// panel to dial the new address, and — for a panel that is not connected at
    /// all, and so cannot be asked — start it over the cable.
    fn apply_mode(&self) {
        let mode = self.mode();
        let target = self.address();
        let handle = self.handle.clone();
        let problem = Arc::clone(&self.problem);
        let current_mode = Arc::clone(&self.mode);
        let adb = self.adb.clone();
        let port = self.port;
        let _ = std::thread::Builder::new()
            .name("magneo-link".to_owned())
            .spawn(move || {
                let mut failure = None;
                if mode == DeviceLinkMode::Wired {
                    match adb.as_deref() {
                        Some(adb) => failure = usb_link::prepare(adb, port).err(),
                        None => failure = Some(DeviceLinkProblem::AdbMissing),
                    }
                }
                // The cable check takes a moment and the switch does not wait for
                // it, so the result is only stored while it still describes the
                // path in use.
                if *current_mode
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    == mode
                {
                    *problem
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = failure;
                }
                handle.relink(&target);
                // A panel that is connected now drops the socket to reconnect on
                // the new address, so "connected" is false for a moment either
                // way. The wait is what separates "moving" from "not there".
                std::thread::sleep(Duration::from_secs(3));
                if handle.is_connected() {
                    return;
                }
                let Some(adb) = adb.as_deref() else {
                    return;
                };
                if let Err(error) = usb_link::launch(adb, &target) {
                    *problem
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error);
                }
            });
    }

    /// Hands the person's picture to the runtime, or takes it away.
    ///
    /// An inherent method rather than part of the link's contract with the
    /// settings window: the page only knows that a background exists and can be
    /// cleared, while sending it to the runtime is this side's business.
    fn push_background(&self) {
        let path = self
            .config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .background
            .clone();
        let _ = self.runtime.send(RuntimeCommand::SetModelBackground(path));
    }
}

/// This machine's address on the network the default route leaves by.
///
/// No packet is sent: connecting a datagram socket only asks the routing table
/// which local address would carry one, which is exactly the question here.
fn local_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

impl DeviceLink for ProductDeviceLink {
    fn address(&self) -> String {
        match self.mode() {
            // The panel dials its own loopback and the tunnel carries it here.
            DeviceLinkMode::Wired => format!("127.0.0.1:{}", self.port),
            DeviceLinkMode::Wireless => self.wireless_address(),
        }
    }

    fn accepts_background(&self, path: &std::path::Path) -> bool {
        // The header alone: whether the picture can be decoded is answered when
        // it is fitted to the canvas, and a file with no readable picture header
        // will never get that far.
        image::image_dimensions(path).is_ok()
    }

    fn config(&self) -> DeviceOverlayConfig {
        // Cloned under the lock rather than borrowed: the page edits its own
        // copy and pushes it back, so nothing may hold this one open.
        self.config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn live(&self) -> Option<LiveLink> {
        let peer = self.handle.peer_address()?;
        // The road is read off the peer, not off the setting. A listener bound
        // to every interface can only be reached on loopback by something
        // inside this machine, and the one thing that does that is the debug
        // bridge's reverse tunnel — so a loopback peer is the cable even when
        // the setting says network, and a routable peer is the network even
        // when the setting says cable.
        let mode = if peer.ip().is_loopback() {
            DeviceLinkMode::Wired
        } else {
            DeviceLinkMode::Wireless
        };
        let local = match mode {
            DeviceLinkMode::Wired => format!("127.0.0.1:{}", self.port),
            // The panel reached a LAN address, and the routing table's answer is
            // the one it reached unless this machine has several networks — in
            // which case the socket's own local address would be the better
            // answer but is not what `peer` carries.
            DeviceLinkMode::Wireless => self.wireless_address(),
        };
        Some(LiveLink {
            mode,
            peer: peer.ip().to_string(),
            local,
        })
    }

    fn mode(&self) -> DeviceLinkMode {
        ProductDeviceLink::mode(self)
    }

    fn set_mode(&self, mode: DeviceLinkMode) {
        if self.mode() != mode {
            *self
                .mode
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = mode;
            self.persist();
            // Drop the other path's verdict in the same breath as the switch. A
            // watchdog tick that began before this call is still in flight and
            // would otherwise land afterwards, reporting a cable problem on a
            // link that no longer uses the cable.
            if mode != DeviceLinkMode::Wired {
                *self
                    .problem
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            }
        }
        // Re-applied even when the mode did not change: choosing the cable again
        // after replugging it is the way to reopen a tunnel the debug server
        // dropped, and it would be odd for that to do nothing.
        self.apply_mode();
    }

    fn retry(&self) {
        // The same three steps as a mode switch, run again because the person
        // asking has probably just replugged the cable. Running them on the
        // switch's path rather than a second one keeps a single definition of
        // what "the link is up" means.
        self.apply_mode();
    }

    fn state(&self) -> DeviceLinkState {
        if self.handle.is_connected() {
            return DeviceLinkState::Connected;
        }
        // A cable problem only describes the cable path. Over the network the
        // panel is not supposed to be on the cable at all, so a verdict left
        // over from the last wired tick must not be shown as the reason a
        // wireless link is down — it would send a person to check a cable that
        // has nothing to do with the connection they chose.
        if self.mode() != DeviceLinkMode::Wired {
            return DeviceLinkState::Waiting;
        }
        match *self
            .problem
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            Some(problem) => DeviceLinkState::Unavailable(problem),
            None => DeviceLinkState::Waiting,
        }
    }

    fn apply_overlay(&self, config: &DeviceOverlayConfig) {
        // Whatever trending line is already on screen travels with the new
        // strip: the rest of the page can change without the banner falling back
        // to the typed sentence for a refresh interval.
        let line = if config.banner_hot == BannerHot::Off {
            // Switching the source off also drops the last title. Holding it
            // would show a sentence from a list fetched hours ago the moment the
            // source is turned back on, until the worker catches up.
            *self
                .hot_line
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            None
        } else {
            self.hot_line()
        };
        self.handle.set_overlay(Some(Arc::new(overlay_for(
            config,
            line.as_deref(),
            self.status_line
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_deref(),
            self.caps_lock.load(Ordering::Relaxed),
        ))));
        let mut stored = self
            .config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let background_changed = stored.background != config.background;
        *stored = config.clone();
        drop(stored);
        self.persist();
        // A new picture is a new set of model resources, which is the one thing
        // on this page that is not a strip setting: the panel has to be handed a
        // different scene, so the runtime re-stages the cat.
        if background_changed {
            self.push_background();
        }
    }

    fn request_preview(&self, enabled: bool) {
        self.handle.set_preview_enabled(enabled);
    }

    fn preview(&self) -> Option<(u64, Arc<Vec<u8>>)> {
        let (revision, jpeg) = self.handle.preview();
        jpeg.map(|jpeg| (revision, jpeg))
    }
}

/// The placeholder the panel substitutes with a line of its own.
///
/// The list lives on the panel rather than here because the rotation has to
/// keep running while this program is closed: the clock is already the panel's,
/// and a slogan that only changes when the host reconnects would sit on the
/// same line for a week. Sending a marker instead of a sentence also keeps the
/// reconnects honest — the panel repaints its strip every minute, so it notices
/// the hour change on its own.
const RANDOM_BANNER_PLACEHOLDER: &str = "{random}";

/// Builds the placeholder that stands for "the panel picks a sentence".
///
/// The plain marker stays the form this build writes when the person has
/// touched nothing, because it is what older panels already understand. The
/// moment pools or own sentences are in play the marker grows a spec: the pool
/// ids before the first `|`, the person's sentences after it, one per pipe.
/// The panel parses that spec; everything except this placeholder still
/// substitutes clock fields as before.
///
/// The spec is capped well under the panel's text bound, because a sentence
/// list that outgrew the wire would silently vanish at the other end — the
/// tail is dropped whole rather than split mid-sentence.
fn random_banner_spec(config: &DeviceOverlayConfig) -> String {
    const SPEC_BUDGET: usize = 900;
    let pools = config.banner_pools.spec();
    let customs: Vec<&str> = config
        .banner_custom
        .split(['；', ';', '|', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if pools.is_empty() && customs.is_empty() {
        return RANDOM_BANNER_PLACEHOLDER.to_owned();
    }
    let mut spec = format!("{{random:{pools}");
    for line in customs {
        if spec.len() + 1 + line.len() > SPEC_BUDGET {
            break;
        }
        spec.push('|');
        spec.push_str(line);
    }
    spec.push('}');
    spec
}

/// The wire form of the strip.
///
/// Typography comes from `Overlay::default_strip` and only the text travels, so
/// the page can stay a text editor instead of growing a font picker: the panel's
/// three lines are a design, not a document.
fn overlay_for(
    config: &DeviceOverlayConfig,
    hot: Option<&str>,
    status: Option<&str>,
    caps_lock: bool,
) -> Overlay {
    if !config.enabled || config.band_px == 0 {
        let mut off = Overlay::default_strip();
        off.band_px = 0;
        off.lines.clear();
        return off;
    }
    let mut strip = Overlay::default_strip();
    strip.band_px = config.band_px;
    // The order is the person's intent: a trending line is something happening
    // now, so it wins over both the typed sentence and the fixed pools. The
    // panel is told nothing about which of the three it is receiving.
    let banner = if let Some(hot) = hot {
        hot.to_owned()
    } else if config.banner_random {
        random_banner_spec(config)
    } else {
        config.banner.clone()
    };
    let texts = [config.clock.clone(), config.date.clone(), banner];
    for (line, text) in strip.lines.iter_mut().zip(texts) {
        line.text = text;
    }
    // The banner is the one line a person is allowed to typograph, so its size
    // and face travel with the text instead of being fixed here: the panel
    // applies whatever arrives, and the card's own lines keep the type the
    // layout was drawn around.
    if let Some(line) = strip.lines.last_mut() {
        line.size_px = config.banner_size;
        line.style = config.banner_style.code();
        // The "low" style is a size and a place as much as a look: the line
        // gives up its anchor position so it sits near the bottom edge as a
        // quiet caption rather than as a label the picture is arranged around.
        if config.banner_style == BannerStyle::Low {
            line.size_px = LOW_BANNER_SIZE;
            line.center_y = LOW_BANNER_CENTER_Y;
        }
        // The four playful faces are numbered in the order the panel's app
        // loads them; the three firmware faces keep the codes they have always
        // had.
        line.font = match config.banner_font {
            BannerFont::Kuaile => Font::Bundled(0),
            BannerFont::Butter => Font::Bundled(1),
            BannerFont::Hand => Font::Bundled(2),
            BannerFont::XiaoWei => Font::Bundled(3),
            BannerFont::Rounded => Font::Rounded,
            BannerFont::System => Font::System,
            BannerFont::Mono => Font::Mono,
        };
        // The panel breaks the line itself, because a random banner is chosen
        // there and never passes through here. This only carries how willing it
        // should be.
        line.rows = match config.banner_rows {
            BannerRows::Auto => Rows::Auto,
            BannerRows::One => Rows::One,
            BannerRows::Two => Rows::Two,
        };
    }
    // The plugin's label travels as a fourth line rather than as part of any of
    // the three: the panel draws text it is given and knows nothing about
    // plugins, and a line of its own is the only shape that leaves the card, the
    // date and the banner exactly where the layout put them. A panel that was
    // built before this line existed reads the count and draws it too — the
    // format has always carried a list, not a fixed three.
    if let Some(text) = status.and_then(short_status) {
        strip.lines.push(OverlayLine {
            text,
            size_px: STATUS_LINE_SIZE,
            // The lock is carried by the colour rather than by another
            // character: the line answers two questions at once — which method
            // and whether it comes out in capitals — and the second one has no
            // room for words beside the first.
            color: if caps_lock {
                STATUS_LOCKED_COLOR
            } else {
                STATUS_LINE_COLOR
            },
            align: Align::Right,
            weight: Weight::Regular,
            font: Font::Rounded,
            center_y: STATUS_LINE_CENTER_Y,
            // One row: a name is a label, not a sentence. A panel that cannot
            // fit it clips at the bezel rather than growing a second row and
            // pushing the whole strip out of the layout it was drawn around.
            rows: Rows::One,
            style: 0,
        });
    }
    strip
}

/// The one character that says which input method is on.
///
/// The first character of the method's own name is the whole distinction:
/// "五笔" and "拼音" begin with two different characters, and nothing else on a
/// panel that already carries a clock, a date and a banner needs to spell them
/// out. The vendor prefix is dropped the same way, and a method the system names
/// in another script is named in the Chinese the rest of the strip uses — a line
/// of Latin capitals beside a clock reads as a status code, not as a name.
///
/// A method nobody has mapped keeps its own first two characters: one is the
/// convention above, but two is what keeps an unfamiliar name identifiable at
/// the size the line is drawn.
fn short_status(label: &str) -> Option<String> {
    let text = label.trim();
    if text.is_empty() {
        return None;
    }
    let lower = text.to_lowercase();
    let (short, width) = if text.contains("五笔") || lower.contains("wubi") {
        ("五", 1)
    } else if text.contains("拼音") || lower.contains("pinyin") {
        ("拼", 1)
    } else if text.contains("日文") || text.contains("日语") || lower.contains("japanese") {
        ("日", 1)
    } else if text.contains("英文")
        || text.contains("英语")
        || text.contains("美式")
        || lower.contains("english")
        || !text.chars().any(is_han)
    {
        ("英", 1)
    } else {
        let stripped = text
            .trim_start_matches("微软")
            .trim_start_matches("Microsoft")
            .trim();
        (if stripped.is_empty() { text } else { stripped }, 2)
    };
    let clipped: String = short.chars().take(width).collect();
    (!clipped.is_empty()).then_some(clipped)
}

/// Whether a character is a Han ideograph, in the range the panel's own faces
/// draw.
///
/// The test is deliberately narrow rather than "any non-ASCII": a Japanese or
/// Korean name that reached this point is not the English keyboard, and treating
/// a whole script as one case would relabel it.
fn is_han(character: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&character)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_method_is_named_by_itself_rather_than_by_its_vendor() {
        assert_eq!(short_status("微软五笔").as_deref(), Some("五"));
        assert_eq!(short_status("微软拼音").as_deref(), Some("拼"));
        assert_eq!(short_status("Microsoft Wubi").as_deref(), Some("五"));
        assert_eq!(short_status("搜狗拼音输入法").as_deref(), Some("拼"));
    }

    #[test]
    fn an_english_layout_reads_as_the_language_the_strip_is_written_in() {
        assert_eq!(short_status("美式键盘").as_deref(), Some("英"));
        assert_eq!(short_status("English (US)").as_deref(), Some("英"));
        // A bare layout code is not a name: it becomes the language it stands
        // for, because a line of capitals beside a clock reads as an error.
        assert_eq!(short_status("ENG").as_deref(), Some("英"));
        assert_eq!(short_status("US").as_deref(), Some("英"));
        assert_eq!(
            short_status("Very Long Method Name").as_deref(),
            Some("英")
        );
    }

    #[test]
    fn an_unmapped_name_keeps_two_characters_of_its_own() {
        assert_eq!(short_status("某某形码").as_deref(), Some("某某"));
        assert_eq!(short_status("  ").as_deref(), None);
        assert_eq!(short_status("五笔字型超长名字").as_deref(), Some("五"));
    }

    #[test]
    fn the_strip_carries_the_label_as_a_fourth_line_beside_the_clock() {
        let config = DeviceOverlayConfig::default();
        let overlay = overlay_for(&config, None, Some("微软拼音"), false);
        assert_eq!(overlay.lines.len(), 4);
        let status = overlay.lines.last().expect("the label line");
        assert_eq!(status.text, "拼");
        assert_eq!(status.align, Align::Right);
        assert_eq!(status.center_y, STATUS_LINE_CENTER_Y);
        // The three designed lines keep the places they had: a label must not
        // push the clock, the date or the banner around.
        let untouched = overlay_for(&config, None, None, false);
        for (with, without) in overlay.lines.iter().zip(untouched.lines.iter()) {
            assert_eq!(with.center_y, without.center_y);
            assert_eq!(with.size_px, without.size_px);
        }
    }

    #[test]
    fn the_case_lock_repaints_the_label_instead_of_adding_a_character() {
        let config = DeviceOverlayConfig::default();
        let locked = overlay_for(&config, None, Some("微软五笔"), true);
        let unlocked = overlay_for(&config, None, Some("微软五笔"), false);
        assert_eq!(locked.lines.len(), unlocked.lines.len());
        let locked_line = locked.lines.last().expect("the label line");
        let unlocked_line = unlocked.lines.last().expect("the label line");
        // Same text, same place, different colour: a second character beside the
        // method was read as part of its name ("五 大" reads as "五大").
        assert_eq!(locked_line.text, unlocked_line.text);
        assert_eq!(locked_line.text, "五");
        assert_eq!(unlocked_line.color, STATUS_LINE_COLOR);
        assert_eq!(locked_line.color, STATUS_LOCKED_COLOR);
    }

    #[test]
    fn a_disabled_strip_has_no_label_either() {
        let mut config = DeviceOverlayConfig::default();
        config.enabled = false;
        assert!(overlay_for(&config, None, Some("拼音"), true).lines.is_empty());
    }
}
