//! The round panel's own page: its address, the strip under the picture, and a
//! live view of what the panel is showing.
//!
//! The picture is not drawn here. This product streams geometry to the panel and
//! never rasterises, so the only place a finished frame exists is the panel
//! itself; the preview is a JPEG the panel sends back over the same socket. That
//! is also why the preview is the honest one: it shows what the hardware shows,
//! round bezel and all.

use std::sync::Arc;
use std::time::Duration;

use bongocat_platform::{ModelSourcePickerError, ModelSourcePickerOutcome, pick_picture};
use bongocat_ui_protocol::{SettingsError, SettingsErrorCode};
use gpui_kit::{App, Context, Global};

use super::SettingsView;
use super::model_actions::model_source_picker_error;

/// The sidebar entry a device run opens on.
///
/// The host seeds the process-owned navigation memory with it before the first
/// window exists, so a start that exists to drive a panel lands on the panel's
/// page instead of on the appearance page. The index lives here rather than in
/// the host so the sidebar order keeps one owner.
pub fn device_page_index() -> usize {
    super::navigation::SettingsNavigationPage::DeviceScreen.index()
}

/// How long to wait between checks while a snapshot request is outstanding.
///
/// The panel answers a request within a couple of frames; this only bounds how
/// often the page looks while it waits.
const PREVIEW_TICK: Duration = Duration::from_millis(120);

/// How many checks before a request is abandoned.
///
/// 14 × 120 ms is nearly two seconds, which covers a panel that is busy drawing
/// and a link that hiccups, without leaving the capture on indefinitely.
const PREVIEW_ATTEMPTS: usize = 14;

/// How often the page re-reads whether a panel is connected.
///
/// One second matches the publisher's own tick, so the page cannot show a state
/// the publisher has already left, and the read is a single atomic load.
const STATUS_POLL: Duration = Duration::from_millis(1000);

/// Which of the panel's faces the banner is written in.
///
/// Three, because the panel firmware ships three: its decorative Chinese face,
/// the system sans-serif, and a monospace. Anything else would have to be
/// installed on the device, and the page has no way to offer that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerFont {
    /// 站酷快乐体 — a chunky cartoon face, the closest match to the artwork.
    Kuaile,
    /// 站酷庆科黄油体 — heavy and rounded, with more weight than the cartoon.
    Butter,
    /// 马善政手写体 — brush writing, for a line that reads as a note.
    Hand,
    /// 站酷小薇体 — a light serif, quiet next to the others.
    XiaoWei,
    /// The rounded Chinese face the panel's firmware ships.
    Rounded,
    /// The panel's own sans-serif.
    System,
    /// Fixed-width, for anyone who wants the line to read as a readout.
    Mono,
}

impl BannerFont {
    pub fn id(self) -> &'static str {
        match self {
            Self::Kuaile => "kuaile",
            Self::Butter => "butter",
            Self::Hand => "hand",
            Self::XiaoWei => "xiaowei",
            Self::Rounded => "rounded",
            Self::System => "system",
            Self::Mono => "mono",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "kuaile" => Some(Self::Kuaile),
            "butter" => Some(Self::Butter),
            "hand" => Some(Self::Hand),
            "xiaowei" => Some(Self::XiaoWei),
            "rounded" => Some(Self::Rounded),
            "system" => Some(Self::System),
            "mono" => Some(Self::Mono),
            _ => None,
        }
    }
}

/// How the banner is dressed on the panel.
///
/// The codes travel as the line's style halfword and the drawing lives entirely
/// on the panel: only the choice crosses the wire. The first code is plain text
/// so a panel older than this setting reads zero and behaves as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerStyle {
    /// Bare text, the way the strip has always looked.
    Plain,
    /// A dark pill behind the line, like a badge.
    Pill,
    /// The words before the first punctuation in amber, the rest in white.
    TwoTone,
    /// A pink paw print at each side of the line.
    Paws,
    /// Smaller and lower, so the line reads as part of the scene.
    Low,
    /// The line at half opacity, blended into the black.
    Fade,
    /// A speech bubble whose tail points at the cat.
    Bubble,
    /// One colour per character, pastel on black.
    Rainbow,
    /// Characters alternating high and low, skipping along the row.
    Wave,
    /// A cat kaomoji at each side of the line.
    Kaomoji,
    /// A pink jelly capsule with a highlight and dark plum text.
    Jelly,
    /// A brass plate with corner screws and engraved text.
    Brass,
    /// A wood plank with grain and cream text.
    Wood,
    /// A white enamel sign with a navy border and mounting holes.
    Enamel,
    /// A pink plate with a white double border and side hearts.
    PinkSweet,
    /// A near-black plate with a gold border and gold text.
    BlackGold,
    /// A cream tag hanging from a string, slightly tilted.
    Tag,
}

impl BannerStyle {
    pub fn id(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Pill => "pill",
            Self::TwoTone => "two-tone",
            Self::Paws => "paws",
            Self::Low => "low",
            Self::Fade => "fade",
            Self::Bubble => "bubble",
            Self::Rainbow => "rainbow",
            Self::Wave => "wave",
            Self::Kaomoji => "kaomoji",
            Self::Jelly => "jelly",
            Self::Brass => "brass",
            Self::Wood => "wood",
            Self::Enamel => "enamel",
            Self::PinkSweet => "pink-sweet",
            Self::BlackGold => "black-gold",
            Self::Tag => "tag",
        }
    }

    /// The wire code, which is the panel's `STYLE_*` numbering.
    pub fn code(self) -> u16 {
        match self {
            Self::Plain => 0,
            Self::Pill => 1,
            Self::TwoTone => 2,
            Self::Paws => 3,
            Self::Low => 4,
            Self::Fade => 5,
            Self::Bubble => 6,
            Self::Rainbow => 7,
            Self::Wave => 8,
            Self::Kaomoji => 9,
            Self::Jelly => 10,
            Self::Brass => 11,
            Self::Wood => 12,
            Self::Enamel => 13,
            Self::PinkSweet => 14,
            Self::BlackGold => 15,
            Self::Tag => 16,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "plain" => Some(Self::Plain),
            "pill" => Some(Self::Pill),
            "two-tone" => Some(Self::TwoTone),
            "paws" => Some(Self::Paws),
            "low" => Some(Self::Low),
            "fade" => Some(Self::Fade),
            "bubble" => Some(Self::Bubble),
            "rainbow" => Some(Self::Rainbow),
            "wave" => Some(Self::Wave),
            "kaomoji" => Some(Self::Kaomoji),
            "jelly" => Some(Self::Jelly),
            "brass" => Some(Self::Brass),
            "wood" => Some(Self::Wood),
            "enamel" => Some(Self::Enamel),
            "pink-sweet" => Some(Self::PinkSweet),
            "black-gold" => Some(Self::BlackGold),
            "tag" => Some(Self::Tag),
            _ => None,
        }
    }
}

/// Which sentence pools the panel rotates a random banner through.
///
/// Five switches rather than one list so the page never needs a control the
/// settings kit does not have: a pool that is off simply contributes nothing.
/// With everything on the rotation is the union, and with everything off the
/// panel falls back to the whole set rather than going blank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BannerPools {
    /// Comfort and encouragement — what the first build shipped.
    pub heal: bool,
    /// Deadpan office-cat jokes.
    pub fun: bool,
    /// Short lines about the scene rather than the reader.
    pub poem: bool,
    /// Cat-voiced lines, heavy on the 喵.
    pub moe: bool,
    /// Lines picked by the hour: morning, noon, evening, late night.
    pub time: bool,
}

impl Default for BannerPools {
    fn default() -> Self {
        Self {
            heal: true,
            fun: true,
            poem: true,
            moe: true,
            time: true,
        }
    }
}

impl BannerPools {
    /// The enabled pool ids in wire order, or all of them when nothing is
    /// enabled — a rotation the person emptied should fall back to the whole
    /// set rather than to one stale sentence.
    pub fn spec(&self) -> String {
        let mut ids = Vec::new();
        if self.heal {
            ids.push("heal");
        }
        if self.fun {
            ids.push("fun");
        }
        if self.poem {
            ids.push("poem");
        }
        if self.moe {
            ids.push("moe");
        }
        if self.time {
            ids.push("time");
        }
        if ids.len() == 5 || ids.is_empty() {
            return String::new();
        }
        ids.join(",")
    }
}

/// How many rows the banner is allowed to take.
///
/// <p>The panel does the breaking, because a random banner is chosen there and
/// the host never sees the sentence. This setting only says how willing it
/// should be — a short line reads best on one row, and a sentence that fills
/// the width of a round panel reads better as two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerRows {
    /// Break only when the text would run under the bezel.
    Auto,
    /// Keep it on one row whatever happens.
    One,
    /// Two rows, split at the space or punctuation nearest the middle.
    Two,
}

impl BannerRows {
    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::One => "one",
            Self::Two => "two",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "auto" => Some(Self::Auto),
            "one" => Some(Self::One),
            "two" => Some(Self::Two),
            _ => None,
        }
    }
}

/// Where a banner that is not the person's own text comes from.
///
/// The panel only ever receives a finished string, so a hot-topic line is not a
/// protocol feature: this side fetches it and sends it as the banner. The choice
/// is stored here because it is a preference about what the panel says, not
/// about how it is reached.
///
/// `Off` is the default and the state every file written before this setting
/// existed reads as, which is what keeps an upgrade from silently replacing the
/// line a person typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerHot {
    /// The banner is whatever the fields above say it is.
    Off,
    /// The top of Weibo's trending list, one title per refresh.
    Weibo,
}

impl BannerHot {
    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Weibo => "weibo",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "weibo" => Self::Weibo,
            _ => Self::Off,
        }
    }
}

/// The strip settings the page edits.
///
/// The panel's own picture is behind the cat rather than part of the strip: the
/// background travels with the model's resources, so what the page owns about
/// it is the file the person chose and nothing else.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceOverlayConfig {
    /// The picture behind the cat, or `None` for the plain panel.
    ///
    /// A path to the file the person picked, kept as they picked it: fitting it
    /// to the canvas is the model's job, because the canvas belongs to the
    /// model.
    pub background: Option<std::path::PathBuf>,
    pub enabled: bool,
    pub band_px: u32,
    pub clock: String,
    pub date: String,
    pub banner: String,
    /// Whether the banner is the text below or a line the publisher picks.
    ///
    /// The panel has no idea which is in force and does not need to: both
    /// travel as the same string. Keeping the two apart here means switching
    /// back does not lose whatever the person typed.
    pub banner_random: bool,
    /// Point size of the banner on the panel.
    pub banner_size: u16,
    pub banner_font: BannerFont,
    pub banner_rows: BannerRows,
    /// How the banner is dressed on the panel.
    pub banner_style: BannerStyle,
    /// Which random pools are in rotation.
    pub banner_pools: BannerPools,
    /// The person's own sentences, one per `；`, rotated with the pools.
    pub banner_custom: String,
    /// Whether the banner is a trending topic instead of anything above.
    ///
    /// Takes precedence over both the typed text and the random rotation: a
    /// person who turned the trending list on asked for what is happening, and
    /// a pool of fixed sentences is the opposite of that. Switching it back to
    /// `Off` restores whatever was typed without touching it.
    pub banner_hot: BannerHot,
    /// How long one trending title stays on the panel, in seconds.
    ///
    /// A person reads at their own speed and the panel is a desk object looked
    /// at in passing, so a fixed step is wrong in both directions: too long and
    /// a ten-item list takes forever to come round, too short and the line
    /// changes while it is being read.
    pub banner_hot_interval: u16,
}

impl Default for DeviceOverlayConfig {
    fn default() -> Self {
        Self {
            background: None,
            enabled: true,
            // Matches `Overlay::default_strip`: a full-surface layer, so the
            // clock and date sit on a card in the upper-left corner where the
            // panel is still wide, and only the banner is left at the bottom.
            band_px: 800,
            clock: "{HH}:{mm}".to_owned(),
            // Short on purpose: the card is under 150px wide, and a four-digit
            // year alone would push the weekday past its edge.
            date: "{MM}-{dd} {W}".to_owned(),
            banner: "今天也要加油".to_owned(),
            banner_random: false,
            banner_size: 30,
            banner_font: BannerFont::Kuaile,
            banner_rows: BannerRows::Auto,
            banner_style: BannerStyle::Plain,
            banner_pools: BannerPools::default(),
            banner_custom: String::new(),
            banner_hot: BannerHot::Off,
            banner_hot_interval: 6,
        }
    }
}

/// How the panel reaches this machine.
///
/// The two are not two names for the same cable: over Wi-Fi the panel dials this
/// machine's LAN address and frames go by datagram, while over USB it dials a
/// loopback port that the cable forwards, and there is no datagram path through
/// that tunnel at all. The switch exists because which one is better depends on
/// where the panel is plugged in, not on a setting this program can discover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceLinkMode {
    /// Over the local network.
    Wireless,
    /// Over the USB cable, through the debug bridge's reverse tunnel.
    Wired,
}

impl DeviceLinkMode {
    /// The identifier this mode is stored under.
    pub fn id(self) -> &'static str {
        match self {
            Self::Wireless => "wireless",
            Self::Wired => "wired",
        }
    }

    /// Reads back [`Self::id`]; anything unknown is the network, which is the
    /// path that works without a cable being plugged in.
    pub fn from_id(id: &str) -> Self {
        if id == "wired" {
            Self::Wired
        } else {
            Self::Wireless
        }
    }
}

/// Why the cable path cannot work here.
///
/// The page has to say which one it is: "not connected" covers a panel that is
/// switched off, a cable that is not plugged in and a debug bridge that is not
/// installed, and only the last one is a thing the person has to fix on this
/// machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceLinkProblem {
    /// No `adb` on this machine, so no tunnel can be opened.
    AdbMissing,
    /// `adb` is there but sees no device on the other end of the cable.
    NoCable,
    /// The device is on the bus but its debug daemon has not answered: `adb`
    /// lists it as `offline` or `unauthorized`. This is the case a person can
    /// fix by replugging, so it must not read as "nothing is plugged in".
    UsbNotReady,
    /// The tunnel to this machine's own port could not be opened.
    TunnelFailed,
    /// The tunnel works but the panel would not start over it.
    LaunchFailed,
}

/// What the page says about the link right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceLinkState {
    /// A panel is on the socket.
    Connected,
    /// The publisher is listening and nobody is connected.
    Waiting,
    /// This mode cannot work until something outside the program is fixed.
    Unavailable(DeviceLinkProblem),
}

/// How the panel that is on the socket right now actually got here.
///
/// Deliberately a different thing from [`DeviceLinkMode`]. That one is what the
/// person selected, and it describes what the product is trying to arrange.
/// This one is what the socket reports, and it is the only answer that stays
/// true when the panel finds this machine on its own: the setting can say
/// "cable" for days while the panel is dialling the LAN address, and a page
/// that repeats the setting back as if it were a measurement is how "connected
/// over Wi-Fi" ends up displayed as `127.0.0.1` with a USB label next to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveLink {
    /// Which path the connection came in on.
    pub mode: DeviceLinkMode,
    /// The address the panel's connection arrived from — the panel's own
    /// address on whatever network carried it.
    pub peer: String,
    /// The address on this machine the panel reached. Together with `peer` this
    /// is the whole story of the connection, and it is also what tells a person
    /// which of this machine's interfaces the panel can see it on.
    pub local: String,
}

/// What the page needs from whoever owns the link to the panel.
///
/// This crate does not depend on the publisher: the trait is the whole surface
/// the page uses, and the product implements it over its sink handle.
pub trait DeviceLink: Send + Sync + 'static {
    /// The address the panel connects to, for display.
    fn address(&self) -> String;
    /// Which path the panel is expected on.
    fn mode(&self) -> DeviceLinkMode;
    /// How the panel that is connected right now got here, if one is.
    ///
    /// Read separately from [`Self::state`] because it answers a different
    /// question: the state says whether a panel is on the socket, this says by
    /// which road — and the two are updated from the same snapshot so the page
    /// never shows a path that belongs to the previous connection.
    fn live(&self) -> Option<LiveLink>;
    /// Switches paths and pushes the new address to the panel.
    fn set_mode(&self, mode: DeviceLinkMode);
    /// Runs the cable checks again, off the caller's thread.
    ///
    /// The link retries on its own on a short clock, but that clock is four
    /// seconds and the person in front of the machine has already fixed the
    /// cable by the time they press the button — waiting for the next tick reads
    /// as "the button did nothing".
    fn retry(&self);
    /// Whether a panel is connected, and why not when the path itself is broken.
    fn state(&self) -> DeviceLinkState;
    /// Whether this file can be used as the panel's background.
    ///
    /// The dialog only promises that the person picked a file. Whether it is a
    /// picture is decided where the bytes are read, which is the product's side
    /// of this trait - the page has no decoder and should not grow one.
    fn accepts_background(&self, path: &std::path::Path) -> bool;

    /// The strip settings the link is holding right now.
    ///
    /// The link reads them from disk before the settings window exists, so this
    /// is what the page has to start from. Starting from `Default` instead left
    /// the page showing defaults while the panel showed the stored settings —
    /// the trending switch read "off" over a panel that was cycling titles —
    /// and the first edit on any unrelated row pushed the whole default set
    /// back over the stored one.
    fn config(&self) -> DeviceOverlayConfig;
    /// Push the strip to the panel. Called on every edit, so it must be cheap.
    fn apply_overlay(&self, config: &DeviceOverlayConfig);
    /// Ask the panel to start or stop sending snapshots.
    fn request_preview(&self, enabled: bool);
    /// The newest snapshot and the revision that identifies it.
    fn preview(&self) -> Option<(u64, Arc<Vec<u8>>)>;
}

struct DeviceLinkHolder {
    link: Option<Arc<dyn DeviceLink>>,
}

impl Global for DeviceLinkHolder {}

/// Hand the page its link. Called once, before any settings window opens.
pub fn install_device_link(cx: &mut App, link: Arc<dyn DeviceLink>) {
    cx.set_global(DeviceLinkHolder { link: Some(link) });
}

pub(super) fn device_link(cx: &App) -> Option<Arc<dyn DeviceLink>> {
    cx.try_global::<DeviceLinkHolder>()
        .and_then(|holder| holder.link.clone())
}

impl SettingsView {
    pub(crate) fn device_config(&self) -> &DeviceOverlayConfig {
        &self.device_config
    }

    /// Replaces the strip settings and pushes them to the panel.
    pub(crate) fn update_device_config(
        &mut self,
        change: impl FnOnce(&mut DeviceOverlayConfig),
        cx: &mut Context<Self>,
    ) {
        let before = self.device_config.clone();
        change(&mut self.device_config);
        if self.device_config == before {
            return;
        }
        if let Some(link) = device_link(cx) {
            link.apply_overlay(&self.device_config);
        }
        // The strip changed, so the picture on the panel did too: fetch it once.
        // Dragging a slider calls this repeatedly and each call only marks the
        // request as pending, so the capture runs once the value settles.
        self.request_device_preview(cx);
        cx.notify();
    }

    /// Asks the panel for one snapshot, and stops asking as soon as it arrives.
    ///
    /// A snapshot costs the panel a full framebuffer read-back plus a JPEG
    /// encode, which is the most expensive thing this link does per byte. Keeping
    /// that running while nothing changes buys nothing: the picture only moves
    /// when the strip settings move. So the capture is switched on for the length
    /// of one request and off again, and the page shows the result until the next
    /// change.
    ///
    /// Repeat calls while a request is in flight are folded into one follow-up
    /// instead of being dropped — that is what makes dragging a slider end on the
    /// value the person actually stopped at.
    pub(crate) fn request_device_preview(&mut self, cx: &mut Context<Self>) {
        if self.device_preview_ticker {
            self.device_preview_pending = true;
            return;
        }
        let Some(link) = device_link(cx) else {
            return;
        };
        self.device_preview_ticker = true;
        link.request_preview(true);
        cx.spawn(async move |this, cx| {
            // Mostly the panel answers within a frame or two of being asked; the
            // deadline is only there for a panel that stopped drawing.
            for _ in 0..PREVIEW_ATTEMPTS {
                cx.background_executor().timer(PREVIEW_TICK).await;
                let landed = this.update(cx, |view, cx| view.poll_device_preview(cx));
                match landed {
                    Ok(true) => break,
                    Ok(false) => {}
                    // The window is gone; stop the panel capturing.
                    Err(_) => break,
                }
            }
            let again = this
                .update(cx, |view, cx| {
                    view.device_preview_ticker = false;
                    if let Some(link) = device_link(cx) {
                        link.request_preview(false);
                    }
                    std::mem::take(&mut view.device_preview_pending)
                })
                .unwrap_or(false);
            if again {
                this.update(cx, |view, cx| view.request_device_preview(cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Stops the panel's snapshot stream when the page or window goes away.
    pub(crate) fn stop_device_preview(&mut self, cx: &mut Context<Self>) {
        self.device_preview_pending = false;
        if !self.device_preview_ticker {
            return;
        }
        self.device_preview_ticker = false;
        if let Some(link) = device_link(cx) {
            link.request_preview(false);
        }
    }

    /// Keeps the page's connection state current while it is on screen.
    ///
    /// The publisher knows whether a panel is on the socket; the page cannot see
    /// a socket at all. Without this the only way to learn that the cable came
    /// out would be to close and reopen the window, and the page is where a
    /// person goes to find out why nothing is moving.
    pub(crate) fn watch_device_status(&mut self, cx: &mut Context<Self>) {
        self.device_status_ticker = true;
        if let Some(link) = device_link(cx) {
            self.device_link_state = link.state();
            self.device_live_link = link.live();
        }
        if self.device_status_running {
            return;
        }
        self.device_status_running = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STATUS_POLL).await;
                let keep = this.update(cx, |view, cx| view.poll_device_status(cx));
                match keep {
                    Ok(true) => {}
                    // The page was left or the window closed.
                    _ => break,
                }
            }
        })
        .detach();
    }

    /// Stops watching once the page is no longer the visible one.
    pub(crate) fn stop_device_status(&mut self) {
        self.device_status_ticker = false;
    }

    /// One look at the link. Returns whether the loop should keep running.
    fn poll_device_status(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.device_status_ticker {
            return false;
        }
        let Some(link) = device_link(cx) else {
            return false;
        };
        let state = link.state();
        let live = link.live();
        // Both are compared, because the road a panel took can change while the
        // verdict stays the same: the panel can drop the cable and come back
        // over the network, and that moves the address on screen with no change
        // to "connected".
        if state != self.device_link_state || live != self.device_live_link {
            self.device_link_state = state;
            self.device_live_link = live;
            cx.notify();
        }
        true
    }

    /// Switches the path and shows the result of the switch immediately.
    pub(crate) fn set_device_link_mode(&mut self, mode: DeviceLinkMode, cx: &mut Context<Self>) {
        let Some(link) = device_link(cx) else {
            return;
        };
        if link.mode() == mode {
            return;
        }
        link.set_mode(mode);
        // The switch is asynchronous — the tunnel and the panel's own reconnect
        // take a moment — so the page starts from "waiting" rather than keeping
        // the previous mode's answer on screen.
        self.device_link_state = DeviceLinkState::Waiting;
        cx.notify();
    }

    /// Runs the cable checks now, because the person just asked for them.
    ///
    /// The link has its own clock, so this is a shortcut rather than the only
    /// path: it exists so that replugging the cable and pressing the button
    /// answers within a moment instead of within a tick.
    pub(crate) fn retry_device_link(&mut self, cx: &mut Context<Self>) {
        let Some(link) = device_link(cx) else {
            return;
        };
        link.retry();
        // The check is asynchronous and its answer lands in the same place the
        // poll reads, so the page goes back to "working on it" instead of
        // keeping a verdict that may already be stale.
        self.device_link_state = DeviceLinkState::Waiting;
        cx.notify();
    }

    /// Opens the picture dialog and puts what it returns behind the cat.
    ///
    /// Cancelling, and a dialog that cannot open, both leave the picture that is
    /// already there - the same reasoning as the model cover: the dialog is also
    /// how a person changes their mind.
    pub(crate) fn choose_device_background(&mut self, cx: &mut Context<Self>) {
        if self.device_background_picking {
            return;
        }
        self.device_background_picking = true;
        cx.notify();

        let (sender, receiver) = async_channel::bounded(1);
        let picking = move |result| {
            let _ = sender.try_send(result);
        };
        if let Err(error) = pick_picture(picking) {
            self.apply_device_background(Err(error), cx);
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = receiver
                .recv()
                .await
                .unwrap_or(Err(ModelSourcePickerError::BackendUnavailable));
            let _ = this.update(cx, |view, cx| {
                view.apply_device_background(result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Applies the dialog's answer.
    pub(crate) fn apply_device_background(
        &mut self,
        result: Result<ModelSourcePickerOutcome, ModelSourcePickerError>,
        cx: &mut Context<Self>,
    ) {
        self.device_background_picking = false;
        match result {
            Ok(ModelSourcePickerOutcome::Selected(picture)) => {
                // The link is the only thing that can read the file, so it is
                // asked before the choice is stored: a picture that cannot be
                // opened would otherwise be remembered and never appear.
                let accepted = device_link(cx)
                    .is_some_and(|link| link.accepts_background(&picture));
                if !accepted {
                    self.pending_notification =
                        Some(SettingsError::new(SettingsErrorCode::DeviceBackgroundInvalid));
                    return;
                }
                self.update_device_config(|config| config.background = Some(picture), cx);
            }
            Ok(ModelSourcePickerOutcome::Cancelled) => {}
            Err(error) => {
                self.pending_notification = Some(model_source_picker_error(error));
            }
        }
    }

    /// Takes the picture away, leaving the panel with its own background.
    pub(crate) fn clear_device_background(&mut self, cx: &mut Context<Self>) {
        self.update_device_config(|config| config.background = None, cx);
    }

    /// Fetches the newest snapshot, if it is newer than the one on screen.
    ///
    /// Returns whether a new picture was decoded.
    pub(crate) fn poll_device_preview(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(link) = device_link(cx) else {
            return false;
        };
        let Some((revision, jpeg)) = link.preview() else {
            return false;
        };
        if revision == self.device_preview_revision {
            return false;
        }
        self.device_preview_revision = revision;
        // A truncated JPEG keeps the last good picture instead of blanking the
        // panel view: the link is allowed to hiccup without the page flickering.
        if let Some(image) = decode_snapshot(&jpeg) {
            self.device_preview = Some(image);
            cx.notify();
            return true;
        }
        false
    }
}

/// Decodes a snapshot into something GPUI can paint.
///
/// The panel sends JPEG and GPUI's image source takes PNG bytes. The re-encode is
/// a few hundred kilobytes twice a second, which is cheaper than adding a second
/// decoder to the product for one page.
fn decode_snapshot(jpeg: &[u8]) -> Option<Arc<gpui_kit::Image>> {
    let decoded = image::load_from_memory(jpeg).ok()?.into_rgba8();
    let (width, height) = decoded.dimensions();
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        decoded.as_raw(),
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .ok()?;
    Some(Arc::new(gpui_kit::Image::from_bytes(
        gpui_kit::ImageFormat::Png,
        png,
    )))
}
