//! The springs the cat is animated with.
//!
//! Everything here is a target and a second-order response to it, the same
//! primitive the reference uses: `velocity += ((target - value) * stiffness -
//! velocity * damping) * dt`. Nothing in this module knows what a shape is, which
//! is what makes the feel of the animation testable without drawing a frame.
//!
//! The one thing that is not a plain spring is the paws. They do not sway on
//! their own: each one is aimed at the keycap of the most recent press on its
//! half of the board, so typing drives the picture. A press also kicks the paw
//! upward for a moment before the spring pulls it back down onto the key, which
//! is the whole of the "the cat is typing" effect — the reference spends its
//! detail budget there and so does this port.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::TAU;

use crate::geom::Pt;
use crate::keymap::{self, PhysicalKey};

/// One damped dimension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
}

impl Spring {
    pub const fn new(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Where the spring is heading, for callers that ramp the target themselves.
    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn step(&mut self, dt: f32, stiffness: f32, damping: f32) {
        let force = (self.target - self.value) * stiffness;
        let drag = self.velocity * damping;
        self.velocity += (force - drag) * dt;
        self.value += self.velocity * dt;
    }

    pub fn kick(&mut self, impulse: f32) {
        self.velocity += impulse;
    }
}

/// Two damped dimensions, for things that travel across the canvas rather than
/// along one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring2D {
    pub x: Spring,
    pub y: Spring,
}

impl Spring2D {
    pub const fn new(point: Pt) -> Self {
        Self {
            x: Spring::new(point.x),
            y: Spring::new(point.y),
        }
    }

    pub fn set_target(&mut self, point: Pt) {
        self.x.set_target(point.x);
        self.y.set_target(point.y);
    }

    pub fn step(&mut self, dt: f32, stiffness: f32, damping: f32) {
        self.x.step(dt, stiffness, damping);
        self.y.step(dt, stiffness, damping);
    }

    pub fn point(&self) -> Pt {
        Pt::new(self.x.value, self.y.value)
    }
}

/// Where the paws sit when they are not on a key.
pub const PAW_REST: [Pt; 2] = [Pt::new(158.0, 246.0), Pt::new(210.0, 246.0)];

/// Where the mouse sits beside the board, before the pointer displaces it.
pub const MOUSE_CENTER: Pt = Pt::new(78.0, 258.0);

/// Where the tail's tip hangs when it is not reaching for anything.
///
/// The painter's idle curve ends here once its wag is at rest, so this is also
/// the point the reach is measured from: at a reach of zero the tail is a curve
/// that happens to end here, and at one it ends on a keycap instead.
pub const TAIL_REST: Pt = Pt::new(275.0, 196.0);

/// Where the hind foot sits when it is tucked under the haunch.
///
/// It is not a resting pose the reference draws - a tucked foot is hidden by
/// the haunch itself, so the leg is only painted once it is on its way to a key.
/// This is the point it starts from, a few pixels below and behind the hip.
pub const FOOT_REST: Pt = Pt::new(214.0, 234.0);

/// The reference's ease. Flat at both ends, so a value that is sprung in still
/// starts and stops softly, and a pose that blends between two shapes has no
/// kink where it joins either of them.
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How long after the pointer last moved the cat still counts as "on the mouse".
///
/// The reference's `mouseRecent` window: long enough that stopping to read
/// something does not yank the paw off the mouse, short enough that it goes back
/// to its rest pose when the desk is idle.
const MOUSE_RECENT: f32 = 2.2;

/// The pointer speed, in canvas pixels per second, above which the cat hunts.
///
/// The reference's threshold: below it the pointer is a cursor, above it the
/// pointer is prey.
const HUNT_SPEED: f32 = 460.0;

/// How long a paw keeps reaching for a key that has already been released.
///
/// A tap lasts milliseconds and the paw takes a tenth of a second to get
/// anywhere; without this window a fast typist would see the paws never leave
/// their rest pose. The reference calls the same constant `tapHoldWindow`.
const TAP_HOLD: f32 = 0.14;

/// One frame's worth of pose, in the units the painter draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CatView {
    /// Radians. Positive turns to the cat's right.
    pub yaw: f32,
    /// Radians. Positive looks down.
    pub pitch: f32,
    /// Radians. Head roll.
    pub tilt: f32,
    /// Pixels of chest rise.
    pub breath: f32,
    /// Multiplier on the body's height.
    pub squash: f32,
    /// 1 fully open, 0 fully shut.
    pub eye_open: f32,
    /// 0 shut, 1 a fully open yawn.
    pub yawn: f32,
    /// 0 idle, 1 hunting.
    pub hunt: f32,
    pub gaze_x: f32,
    pub gaze_y: f32,
    pub tail_phase: f32,
    /// Where the viewer-left paw is, in canvas pixels.
    pub left_paw: Pt,
    /// Where the viewer-right paw is.
    pub right_paw: Pt,
    /// Pixels the whole cat leans sideways, from reaching for a key.
    pub body_shift_x: f32,
    /// Radians the body leans, from the same reach.
    pub body_tilt: f32,
    /// Pixels the head drops, because a cat that is typing looks at the keys.
    pub head_offset_y: f32,
    /// Radians of ear flick.
    pub ear_twitch: f32,
    /// 0 upright, 1 folded flat. The reference folds the ears 25% while asleep.
    pub ear_fold: f32,
    /// Multiplier on the pupil, which widens on a press.
    pub pupil_scale: f32,
    /// Pixels the mouse beside the board is displaced by the pointer's speed.
    pub mouse_offset: Pt,
    /// 0 to 1: how far the left button is held in.
    pub mouse_press_left: f32,
    /// The same for the right button.
    pub mouse_press_right: f32,
    /// Where the board's sweep of light is, 0 at one corner of the deck and 1
    /// at the other.
    pub marquee_phase: f32,
    /// How far the tail has lifted off the board to tap a key, 0 at rest.
    pub tail_reach: f32,
    /// Where the tip is when it is reaching, in canvas pixels. The idle curve's
    /// own tip is `TAIL_REST`, so this only means anything while `tail_reach`
    /// is above zero.
    pub tail_tip: Pt,
    /// How far the hind foot has come out from under the haunch, 0 tucked.
    /// The reference only paints the leg once this is off zero, because at rest
    /// the haunch covers it entirely.
    pub foot_reach: f32,
    /// Where that foot is kicking, in canvas pixels.
    pub foot_tip: Pt,
    /// 0 sitting up, 1 curled into a ball. Everything the curl moves - the
    /// seat, the body's proportions, the head, the tail - reads off this.
    pub lie: f32,
}

impl CatView {
    /// The pose the reference draws at rest.
    pub const fn rest() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.0,
            tilt: 0.0,
            breath: 0.0,
            squash: 1.0,
            eye_open: 1.0,
            yawn: 0.0,
            hunt: 0.0,
            gaze_x: 0.0,
            gaze_y: 0.0,
            tail_phase: 0.0,
            left_paw: PAW_REST[0],
            right_paw: PAW_REST[1],
            body_shift_x: 0.0,
            body_tilt: 0.0,
            head_offset_y: 0.0,
            ear_twitch: 0.0,
            ear_fold: 0.0,
            pupil_scale: 1.0,
            mouse_offset: Pt::new(0.0, 0.0),
            mouse_press_left: 0.0,
            mouse_press_right: 0.0,
            marquee_phase: 0.0,
            tail_reach: 0.0,
            tail_tip: TAIL_REST,
            foot_reach: 0.0,
            foot_tip: FOOT_REST,
            lie: 0.0,
        }
    }
}

/// Which keycaps are lit, and by how much.
///
/// Separate from [`CatView`] because it is the one piece of the picture that is
/// not a pose: it is a map from key identity to brightness, it decays on its own
/// clock, and unlike the pose it cannot be a `Copy` value. The painter reads it;
/// nothing else does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Press {
    glow: BTreeMap<PhysicalKey, f32>,
    held: BTreeSet<PhysicalKey>,
}

impl Press {
    /// How lit this keycap is, 0 for one nobody is touching.
    pub fn glow(&self, key: PhysicalKey) -> f32 {
        self.glow.get(&key).copied().unwrap_or(0.0)
    }

    pub fn is_held(&self, key: PhysicalKey) -> bool {
        self.held.contains(&key)
    }

    pub fn held(&self) -> impl Iterator<Item = PhysicalKey> + '_ {
        self.held.iter().copied()
    }

    pub fn lit(&self) -> impl Iterator<Item = (PhysicalKey, f32)> + '_ {
        self.glow.iter().map(|(key, glow)| (*key, *glow))
    }

    pub fn is_empty(&self) -> bool {
        self.glow.is_empty() && self.held.is_empty()
    }

    fn hold(&mut self, key: PhysicalKey) {
        self.held.insert(key);
        self.glow.insert(key, 1.0);
    }

    fn release(&mut self, key: PhysicalKey) {
        self.held.remove(&key);
    }

    /// Brightness decay: still-held keys stay at full, the rest fade. The
    /// reference's rate, chosen so a keystroke is visible for about a fifth of a
    /// second without the board looking like a light show.
    fn fade(&mut self, dt: f32) {
        self.glow.retain(|key, glow| {
            if self.held.contains(key) {
                *glow = 1.0;
                return true;
            }
            *glow -= dt * 4.5;
            *glow > 0.01
        });
    }
}

/// The blink cadence. The reference blinks for 0.14 s on a random interval; a
/// fixed interval here keeps a frame reproducible in a test and is invisible at
/// this size.
const BLINK_PERIOD: f32 = 3.4;
const BLINK_CLOSED: f32 = 0.14;

/// A keycap lifting off the board when its key is pressed.
///
/// The reference spawns one per press, gives it an upward velocity and lets
/// drag take it, which is why a burst of typing leaves a trail of caps rising at
/// slightly different angles rather than a stack of labels.
#[derive(Clone, Debug)]
pub struct Badge {
    pub key: PhysicalKey,
    pub position: Pt,
    pub velocity: Pt,
    pub age: f32,
    /// Radians, a small tilt so a burst does not look stamped.
    pub rotation: f32,
    /// Which rung of the burst's column this cap sits on. Kept on the cap so
    /// the next one can step up from it - reading the live count instead would
    /// hand every new cap the same rung once the column was full.
    pub tier: f32,
    /// Age at which the fade starts. Ordinarily three quarters of the way
    /// through the cap's life, but a cap the column has run out of room for is
    /// retired early and fades from wherever it happens to be.
    pub fade_at: f32,
    /// Age at which it is gone. Retirement pulls this in as well as the fade,
    /// so an evicted cap clears the column in a tenth of a second instead of
    /// hanging over the next four presses at three quarters opacity.
    pub dies_at: f32,
}

impl Badge {
    /// Seconds it takes to rise and fade out.
    const LIFETIME: f32 = 1.25;
    /// Where the fade starts on a cap that is allowed to live its full life.
    const FADE_FROM: f32 = 0.62;

    /// 0 at spawn, 1 at the moment it disappears.
    pub fn progress(&self) -> f32 {
        (self.age / Self::LIFETIME).clamp(0.0, 1.0)
    }

    /// 1 until the fade starts, then down to 0 at `dies_at`.
    pub fn opacity(&self) -> f32 {
        if self.age <= self.fade_at {
            return 1.0;
        }
        let span = (self.dies_at - self.fade_at).max(1e-4);
        (1.0 - (self.age - self.fade_at) / span).clamp(0.0, 1.0)
    }
}

/// A "z" drifting off a sleeping cat.
///
/// The reference also throws four-point stars when the cat is petted, but that
/// needs a pointer over the cat, which the device-screen path does not carry.
/// Sleep, on the other hand, is driven entirely by how long the keyboard has
/// been quiet, so it works the same whether the cat is on a floating window or
/// on a panel across the room.
#[derive(Clone, Debug)]
pub struct Sparkle {
    pub position: Pt,
    pub velocity: Pt,
    pub age: f32,
}

impl Sparkle {
    const LIFETIME: f32 = 0.9;

    /// 0 at spawn, 1 at the moment it disappears.
    pub fn progress(&self) -> f32 {
        (self.age / Self::LIFETIME).clamp(0.0, 1.0)
    }
}

/// The live animation state: what the pointer and the keys asked for, smoothed
/// into a pose.
pub struct Motion {
    pub yaw: Spring,
    pub pitch: Spring,
    pub tilt: Spring,
    pub squash: Spring,
    pub gaze_x: Spring,
    pub gaze_y: Spring,
    hunt: Spring,
    time: f32,
    /// Accumulated, not `time * speed`. The wag rate follows `hunt`, so deriving
    /// the phase from absolute time makes it jump by `elapsed * Δrate` every
    /// time the cat settles — the tail snapped a whole cycle instead of easing.
    tail_phase: f32,
    left_paw: Spring2D,
    right_paw: Spring2D,
    body_shift_x: Spring,
    body_tilt: Spring,
    head_offset_y: Spring,
    ear_twitch: Spring,
    ear_fold: Spring,
    pupil_scale: Spring,
    /// The mouse's displacement, and how far each of its buttons is held in.
    mouse_offset: Spring2D,
    mouse_press_left: Spring,
    mouse_press_right: Spring,
    /// The pointer in −1…1 and where it was on the previous frame. The frame
    /// contract carries a position and no velocity, so the speed that displaces
    /// the mouse is measured from the difference.
    pointer: Pt,
    last_pointer: Pt,
    /// False while the settings say to ignore the pointer, so a cat that is told
    /// to look forward does not read the pointer's stale last sample as motion.
    ///
    /// It also starts false: the first sample a session publishes carries no
    /// previous position to measure against, and seeding from the middle of the
    /// canvas would read the distance from there to wherever the pointer actually
    /// is as one enormous flick - a cat that hunts the moment it is opened.
    pointer_follows: bool,
    /// Canvas pixels per second, low-passed; the pointer arrives smoothed but
    /// at whatever rate the transport coalesced it to.
    pointer_velocity: Pt,
    /// When the pointer last moved, in `time` seconds.
    last_mouse_move_at: f32,
    mouse_left_down: bool,
    mouse_right_down: bool,
    /// Whether the left paw is currently resting on the mouse, which leans the
    /// body towards it.
    left_paw_on_mouse: bool,
    press: Press,
    /// When each held key went down, so a paw reaches for the newest key on its
    /// half rather than for whichever one the set happens to name first.
    held_at: BTreeMap<PhysicalKey, f32>,
    /// The last key each paw was sent to, and when — kept past the release so a
    /// tap still moves the paw.
    recent: [(Option<PhysicalKey>, f32); 2],
    /// Keycaps currently in the air.
    badges: Vec<Badge>,
    /// When the last one spawned, so a fast burst can be fanned out instead of
    /// landing on top of itself.
    last_badge_at: f32,
    cascade: usize,
    /// "z"s currently drifting off the cat.
    sparkles: Vec<Sparkle>,
    /// 0 awake, 1 properly asleep. Rises once the keyboard has been quiet long
    /// enough.
    sleepiness: f32,
    /// 0 sitting up, 1 curled into a ball on the board. Follows `sleepiness`
    /// with a threshold, so the curl is the last thing a falling cat does.
    lie: Spring,
    /// 0 shut, 1 a full yawn. The reference yawns once, at forty-two seconds of
    /// silence, and only then starts drifting off at forty-five.
    yawn: f32,
    yawn_timer: f32,
    yawning: bool,
    /// Cleared the moment there is real activity, which is what stops a cat
    /// that has been idle for an hour from yawning again every three seconds.
    yawned_this_idle: bool,
    /// When the keyboard was last touched, in `time` seconds.
    last_key_at: f32,
    last_z_at: f32,
    /// Where the sweep of light on the board is, 0 at one corner and 1 at the
    /// other. Accumulated rather than derived from the clock, because its rate
    /// changes with how many keys are down.
    marquee_phase: f32,
    /// How much a chord speeds the sweep up, springed so a burst of typing fans
    /// the light out instead of teleporting it.
    marquee_boost: Spring,
    /// What each paw is reaching for, if anything — the tail is only ever
    /// offered a key that neither paw has taken.
    paw_keys: [Option<PhysicalKey>; 2],
    /// 0 at rest, 1 fully reached over the board, and the point it reaches for.
    /// Both are sprung, because a tail that snapped onto a keycap would read as
    /// a teleport rather than as a reach.
    tail_reach: Spring,
    tail_tip: Spring2D,
    /// The third key of a chord goes to a hind foot, the fourth to the tail -
    /// the reference's own hand-out order. Both are sprung, and the foot's tip
    /// is stiffer than the tail's because a kick lands and stays put.
    foot_reach: Spring,
    foot_tip: Spring2D,
    /// The key the foot is on, so the tail is only ever offered a key that
    /// neither paw nor foot has taken.
    foot_key: Option<PhysicalKey>,
}

impl Default for Motion {
    fn default() -> Self {
        Self::new()
    }
}

impl Motion {
    pub fn new() -> Self {
        Self {
            yaw: Spring::new(0.0),
            pitch: Spring::new(0.0),
            tilt: Spring::new(0.0),
            squash: Spring::new(1.0),
            gaze_x: Spring::new(0.0),
            gaze_y: Spring::new(0.0),
            hunt: Spring::new(0.0),
            time: 0.0,
            tail_phase: 0.0,
            left_paw: Spring2D::new(PAW_REST[0]),
            right_paw: Spring2D::new(PAW_REST[1]),
            body_shift_x: Spring::new(0.0),
            body_tilt: Spring::new(0.0),
            head_offset_y: Spring::new(0.0),
            ear_twitch: Spring::new(0.0),
            ear_fold: Spring::new(0.0),
            pupil_scale: Spring::new(1.0),
            mouse_offset: Spring2D::new(Pt::new(0.0, 0.0)),
            mouse_press_left: Spring::new(0.0),
            mouse_press_right: Spring::new(0.0),
            pointer: Pt::new(0.0, 0.0),
            last_pointer: Pt::new(0.0, 0.0),
            pointer_follows: false,
            pointer_velocity: Pt::new(0.0, 0.0),
            last_mouse_move_at: f32::NEG_INFINITY,
            mouse_left_down: false,
            mouse_right_down: false,
            left_paw_on_mouse: false,
            press: Press::default(),
            held_at: BTreeMap::new(),
            recent: [(None, 0.0), (None, 0.0)],
            badges: Vec::new(),
            last_badge_at: -1.0,
            cascade: 0,
            sparkles: Vec::new(),
            sleepiness: 0.0,
            lie: Spring::new(0.0),
            yawn: 0.0,
            yawn_timer: 0.0,
            yawning: false,
            yawned_this_idle: false,
            last_key_at: 0.0,
            last_z_at: 0.0,
            marquee_phase: 0.0,
            marquee_boost: Spring::new(0.0),
            paw_keys: [None, None],
            tail_reach: Spring::new(0.0),
            tail_tip: Spring2D::new(TAIL_REST),
            foot_reach: Spring::new(0.0),
            foot_tip: Spring2D::new(FOOT_REST),
            foot_key: None,
        }
    }

    pub fn press(&self) -> &Press {
        &self.press
    }

    /// Points the head at a cursor given in canvas pixels.
    ///
    /// The reference normalises by 290 px across and 260 px down, which is
    /// roughly the canvas, and mixes a little body lean into the turn.
    pub fn look_at(&mut self, cursor_x: f32, cursor_y: f32, head_x: f32, head_y: f32) {
        let dx = ((cursor_x - head_x) / 290.0).clamp(-1.0, 1.0);
        let dy = ((cursor_y - head_y) / 260.0).clamp(-1.0, 1.0);
        self.aim(dx, dy);
    }

    /// Points the head at a cursor already normalised to −1…1, which is the form
    /// the product's pointer arrives in.
    pub fn look_normalized(&mut self, x: f32, y: f32) {
        let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
        if !self.pointer_follows {
            // Back from a stretch of "ignore the pointer": take the pointer's
            // current spot as the previous one, or the first frame reads the
            // whole distance it travelled meanwhile as a sprint.
            self.pointer_follows = true;
            self.last_pointer = Pt::new(x, y);
        }
        self.pointer = Pt::new(x, y);
        self.aim(x, y);
    }

    pub fn look_forward(&mut self) {
        self.pointer_follows = false;
        self.yaw.set_target(0.0);
        self.pitch.set_target(0.0);
        self.tilt.set_target(0.0);
        self.gaze_x.set_target(0.0);
        self.gaze_y.set_target(0.0);
    }

    /// The mouse buttons, as the product reports them every frame.
    ///
    /// The product sends a state rather than a click, so the two edges are found
    /// here: an unchanged frame is not a click and must not kick the paw again.
    pub fn set_mouse_buttons(&mut self, left: bool, right: bool) {
        if left != self.mouse_left_down {
            if left {
                self.mouse_went_down(true);
            } else {
                self.mouse_press_left.set_target(0.0);
            }
        }
        if right != self.mouse_right_down {
            if right {
                self.mouse_went_down(false);
            } else {
                self.mouse_press_right.set_target(0.0);
            }
        }
        self.mouse_left_down = left;
        self.mouse_right_down = right;
    }

    fn aim(&mut self, dx: f32, dy: f32) {
        self.yaw.set_target(dx * 0.62);
        self.pitch.set_target(dy * 0.42);
        self.tilt.set_target(dx * 0.20);
        self.gaze_x.set_target(dx * 3.2);
        self.gaze_y.set_target(dy * 2.6);
    }

    fn mouse_went_down(&mut self, left: bool) {
        // The reference's reaction to a click: the button sinks, the paw that is
        // holding the mouse bounces, and the cat wakes up and looks at it.
        self.sleepiness = 0.0;
        self.cancel_yawn();
        if left {
            self.mouse_press_left.set_target(1.0);
            self.left_paw.y.kick(130.0);
        } else {
            self.mouse_press_right.set_target(1.0);
            self.left_paw.y.kick(110.0);
        }
        self.pupil_scale.set_target(1.12);
        self.ear_twitch.kick(-2.2);
    }

    /// Moves the mouse with the pointer, and decides whether the pointer is prey.
    fn step_mouse(&mut self, dt: f32) {
        if self.pointer_follows {
            // The reference normalises the pointer by 290 canvas pixels, so one
            // unit of the −1…1 position is 290 pixels of travel.
            let travel = Pt::new(
                (self.pointer.x - self.last_pointer.x) * 290.0,
                (self.pointer.y - self.last_pointer.y) * 290.0,
            );
            if travel.x != 0.0 || travel.y != 0.0 {
                self.last_mouse_move_at = self.time;
                // Per second, then low-passed: a position that arrives at the
                // transport's own rate would otherwise jitter the mouse. A zero
                // step has no speed to measure - the first frame after a resume
                // is one - and dividing by it would poison the filter.
                if dt > 0.0 {
                    let blend = (dt * 30.0).min(1.0);
                    self.pointer_velocity.x += (travel.x / dt - self.pointer_velocity.x) * blend;
                    self.pointer_velocity.y += (travel.y / dt - self.pointer_velocity.y) * blend;
                }
            } else {
                // No travel this frame is a stopping pointer, not a stale one.
                let stop = (dt * 12.0).min(1.0);
                self.pointer_velocity.x -= self.pointer_velocity.x * stop;
                self.pointer_velocity.y -= self.pointer_velocity.y * stop;
            }
            self.last_pointer = self.pointer;
        } else {
            self.pointer_velocity = Pt::new(0.0, 0.0);
        }

        let speed = self.pointer_velocity.x.hypot(self.pointer_velocity.y);
        if speed > HUNT_SPEED {
            let boost = ((speed - HUNT_SPEED) / 1100.0).min(1.0);
            self.hunt
                .set_target((self.hunt.target() + (0.45 + boost * 1.15) * dt).min(1.0));
            self.sleepiness = 0.0;
            self.cancel_yawn();
        } else {
            self.hunt
                .set_target((self.hunt.target() - dt * 0.65).max(0.0));
        }

        // The mouse leans away from the pointer's direction of travel. Canvas y
        // grows downwards, hence the sign on the vertical term.
        self.mouse_offset.set_target(Pt::new(
            (self.pointer_velocity.x * 0.0045).clamp(-5.5, 5.5),
            (-self.pointer_velocity.y * 0.0045).clamp(-4.5, 4.5),
        ));
        self.mouse_offset.step(dt, 120.0, 16.0);
        self.mouse_press_left.step(dt, 400.0, 24.0);
        self.mouse_press_right.step(dt, 400.0, 24.0);
    }

    /// Hunting: the pointer is moving fast enough to be prey.
    pub fn set_hunting(&mut self, hunting: bool) {
        self.hunt.set_target(if hunting { 1.0 } else { 0.0 });
    }

    /// A key went down. The paw on that key's half of the board is sent there and
    /// kicked upward, the board lights the keycap, and the cat reacts a little
    /// everywhere else.
    pub fn key_down(&mut self, key: PhysicalKey) {
        self.press.hold(key);
        self.held_at.insert(key, self.time);
        let side = side_of(key);
        self.recent[side] = (Some(key), self.time);
        let paw = if side == 0 {
            &mut self.left_paw
        } else {
            &mut self.right_paw
        };
        // Canvas y grows downwards, so a negative impulse is the paw rising.
        paw.y.kick(-180.0);
        self.squash.kick(-1.3);
        self.ear_twitch.kick(if side == 0 { -3.8 } else { 3.8 });
        self.tilt.kick(if side == 0 { -1.4 } else { 1.4 });
        self.pupil_scale.set_target(1.16);
        self.last_key_at = self.time;
        self.spawn_badge(key);
    }

    /// Lifts a copy of the keycap off the board.
    ///
    /// A fast burst would otherwise stack the caps on one spot, so the reference
    /// cycles a fixed set of sideways offsets: six keys typed quickly read as a
    /// fan rather than a smear. Sideways alone is not enough on this board - a
    /// cap is twenty-two canvas pixels tall and the reference's whole fan spans
    /// about seventeen, so eight caps typed in a second still cover each other.
    /// Each cap therefore starts one tier above the caps already in the air,
    /// which turns the fan into a column that climbs as the burst goes on.
    fn spawn_badge(&mut self, key: PhysicalKey) {
        const SPREAD: [f32; 6] = [-10.0, 14.0, -22.0, 26.0, 2.0, 36.0];
        // The rise between two caps of a burst, in canvas pixels. A cap is
        // twenty-two tall, so this leaves its top third - the part carrying the
        // label - clear of the cap in front of it.
        const TIER_GAP: f32 = 13.0;
        // How many caps the column holds. Four of them span thirty-nine
        // pixels, which is the room between the board and the cat's chin; a
        // fifth would start covering the cat, and the burst stops reading as
        // caps at all.
        const COLUMN: usize = 4;

        if self.time - self.last_badge_at < 0.38 {
            self.cascade = (self.cascade + 1) % SPREAD.len();
        } else {
            self.cascade = 0;
        }
        self.last_badge_at = self.time;

        let Some(anchor) = keymap::canvas_point(key) else {
            return;
        };
        // The column is full: retire the cap that has climbed highest rather
        // than stack the newest one on top of it. It is eased into its fade
        // instead of being cut - a cap that disappears at full opacity reads as
        // a dropped frame - but the fade it is eased into is a short one, so it
        // is gone before the next press wants its rung. Leaving it at the
        // ordinary fade instead kept four full-strength caps plus three ghosts
        // in the air, which is the pile the column exists to prevent.
        const RETIRE_FADE: f32 = 0.10;
        if self.badges.len() >= COLUMN {
            let oldest = &mut self.badges[0];
            if oldest.age < oldest.fade_at {
                oldest.fade_at = oldest.age;
                oldest.dies_at = oldest.age + RETIRE_FADE;
            } else {
                // Already fading and the column is still full: no room left to
                // give it, so this one really has to go.
                self.badges.remove(0);
            }
        }
        // Step up from the rung the last cap took, wrapping at the top. Reading
        // the live count here instead was the bug that started this: once the
        // column was full every new cap got the same rung and they all landed
        // on top of each other.
        let tier = self
            .badges
            .last()
            .map(|badge| (badge.tier + 1.0) % COLUMN as f32)
            .unwrap_or(0.0);
        let dx = SPREAD[self.cascade];
        self.badges.push(Badge {
            key,
            position: Pt::new(
                (anchor.x + dx * 0.45).clamp(55.0, 315.0),
                anchor.y - 26.0 - tier * TIER_GAP,
            ),
            velocity: Pt::new(dx * 0.65, -36.0),
            age: 0.0,
            // Deterministic rather than random: the tilt only has to vary, and a
            // pose that replays identically is what lets the preview be compared.
            rotation: (self.cascade as f32 - 2.5) * 0.028,
            tier,
            fade_at: Badge::LIFETIME * Badge::FADE_FROM,
            dies_at: Badge::LIFETIME,
        });
    }

    /// Drifts the caps upward and lets them go.
    fn step_badges(&mut self, dt: f32) {
        for badge in &mut self.badges {
            badge.age += dt;
            badge.position.x += badge.velocity.x * dt;
            badge.position.y += badge.velocity.y * dt;
            // Drag, not a spring: a cap that is thrown decelerates and stops
            // being interesting, it does not settle back onto the board.
            badge.velocity.x *= 1.0 - dt * 2.4;
            badge.velocity.y *= 1.0 - dt * 1.6;
        }
        self.badges.retain(|badge| badge.age < badge.dies_at);
        if self.badges.len() > 16 {
            let excess = self.badges.len() - 16;
            self.badges.drain(..excess);
        }
    }

    /// The keycaps currently in the air.
    pub fn badges(&self) -> &[Badge] {
        &self.badges
    }

    /// The "z"s drifting off the cat.
    pub fn sparkles(&self) -> &[Sparkle] {
        &self.sparkles
    }

    /// 0 awake, 1 asleep, for anything that wants to follow the cat down.
    pub fn sleepiness(&self) -> f32 {
        self.sleepiness
    }

    /// 0 shut, 1 a fully open yawn.
    pub fn yawn(&self) -> f32 {
        self.yawn
    }

    /// How long since anything happened - a key, or the pointer.
    ///
    /// The reference takes the later of the two and hangs both the yawn and the
    /// sleep ramp off it, so a cat being watched is not a cat left alone. The
    /// pointer clock starts at negative infinity, so an untouched one reads as
    /// zero rather than as an enormous silence.
    fn idle_seconds(&self) -> f32 {
        let last_mouse = if self.last_mouse_move_at.is_finite() {
            self.last_mouse_move_at
        } else {
            0.0
        };
        self.time - self.last_key_at.max(last_mouse)
    }

    /// The one yawn that precedes sleep.
    ///
    /// It is not a separate state with its own clock: the reference hangs it off
    /// the same idle timer as sleep, three seconds earlier, and gives it a fixed
    /// two-and-a-third second shape - a smoothstep open, a hold, a smoothstep
    /// shut. Typing at any point cancels it outright, and so does moving the
    /// pointer, so the yawn only ever appears on a cat that has genuinely
    /// stopped.
    fn step_yawn(&mut self, dt: f32) {
        const START_AT: f32 = 42.0;
        const OPEN_FOR: f32 = 0.65;
        const HOLD_UNTIL: f32 = 1.55;
        const SHUT_BY: f32 = 2.35;

        // The reference counts a pointer move as activity for this timer as well
        // as a key: a cat being watched is not a cat left alone.
        let idle = self.idle_seconds();
        if self.press.held().next().is_some() || idle < 5.0 {
            self.yawning = false;
            self.yawned_this_idle = false;
            self.yawn = (self.yawn - dt * 6.0).max(0.0);
            return;
        }

        if !self.yawning {
            if idle > START_AT && !self.yawned_this_idle {
                self.yawning = true;
                self.yawned_this_idle = true;
                self.yawn_timer = 0.0;
            } else {
                self.yawn = (self.yawn - dt * 4.0).max(0.0);
                return;
            }
        }

        self.yawn_timer += dt;
        let timer = self.yawn_timer;
        self.yawn = if timer < OPEN_FOR {
            let u = timer / OPEN_FOR;
            u * u * (3.0 - 2.0 * u)
        } else if timer < HOLD_UNTIL {
            1.0
        } else if timer < SHUT_BY {
            let u = (SHUT_BY - timer) / (SHUT_BY - HOLD_UNTIL);
            u * u * (3.0 - 2.0 * u)
        } else {
            self.yawning = false;
            0.0
        };
    }

    /// The board's backlight, swept corner to corner.
    ///
    /// Not a backdrop that fades up when the cat is idle: the reference runs the
    /// sweep whenever the skin asks for it, at 0.42 of the diagonal a second, and
    /// a chord of held keys pushes that to 0.82 - which is what makes a handful
    /// of keys read as the light fanning out under the paws.
    fn step_marquee(&mut self, dt: f32) {
        const SWEEP_RATE: f32 = 0.42;
        const SWEEP_BOOST: f32 = 0.40;

        let held = self.press.held().count() as f32;
        self.marquee_boost
            .set_target(((held - 2.0) / 5.0).clamp(0.0, 1.0));
        self.marquee_boost.step(dt, 90.0, 20.0);
        self.marquee_phase =
            (self.marquee_phase + dt * (SWEEP_RATE + SWEEP_BOOST * self.marquee_boost.value)) % 1.0;
    }

    /// Stops a yawn outright, for the two events that are the cat's cue to wake:
    /// a click on the mouse, and a fast pointer.
    fn cancel_yawn(&mut self) {
        self.yawning = false;
        self.yawned_this_idle = false;
    }

    /// Sleeps when the keyboard has been quiet, and wakes the moment it is not.
    ///
    /// The reference waits 45 seconds and then ramps over another 35; the
    /// ramping is what keeps the first "z" from appearing the instant the timer
    /// runs out.
    fn step_sleep(&mut self, dt: f32) {
        let idle = self.idle_seconds();
        if self.press.held().next().is_none() && idle > 45.0 {
            let target = ((idle - 45.0) / 35.0).min(1.0);
            self.sleepiness += (target - self.sleepiness) * dt * 1.5;
            if self.sleepiness > 0.8 && self.time - self.last_z_at > 2.6 {
                self.last_z_at = self.time;
                self.sparkles.push(Sparkle {
                    // Above and to the viewer-right of the seat, which is where
                    // a "z" reads as coming off the head rather than the board.
                    position: Pt::new(184.0 + 42.0, 100.0),
                    velocity: Pt::new(12.0, -18.0),
                    age: 0.0,
                });
            }
        } else {
            self.sleepiness = (self.sleepiness - dt * 5.0).max(0.0);
        }

        for sparkle in &mut self.sparkles {
            sparkle.age += dt;
            sparkle.position.x += sparkle.velocity.x * dt;
            sparkle.position.y += sparkle.velocity.y * dt;
        }
        self.sparkles
            .retain(|sparkle| sparkle.age < Sparkle::LIFETIME);
        if self.sparkles.len() > 8 {
            let excess = self.sparkles.len() - 8;
            self.sparkles.drain(..excess);
        }
    }

    /// Curls the cat into a ball once it is properly asleep.
    ///
    /// The reference starts the curl at 65% of the way asleep and finishes it at
    /// 95%, and springs it rather than jumping: a cat that snapped into a ball
    /// the frame after it nodded off would read as a cut, not as sleep. Below
    /// the threshold the target is zero, so waking up is a straight calm-down.
    fn step_lie(&mut self, dt: f32) {
        /// Where the curl starts, and how much sleep it takes to finish.
        const FROM: f32 = 0.65;
        const RAMP: f32 = 0.30;

        let target = match self.sleepiness > FROM {
            true => ((self.sleepiness - FROM) / RAMP).min(1.0),
            false => 0.0,
        };
        self.lie.set_target(target);
        self.lie.step(dt, 55.0, 14.0);
    }

    /// The curl, smoothed. The reference eases this value wherever it uses it;
    /// a spring on its own leaves a visible kink at the start and end.
    fn lie_smooth(&self) -> f32 {
        smoothstep(self.lie.value)
    }

    pub fn key_up(&mut self, key: PhysicalKey) {
        self.press.release(key);
        self.held_at.remove(&key);
    }
    /// Releases everything, for the moment the product loses the keyboard to
    /// another window: otherwise the paws stay pinned to keys nobody is holding.
    pub fn release_all(&mut self) {
        self.press = Press::default();
        self.held_at.clear();
    }

    pub fn update(&mut self, dt: f32) -> CatView {
        let dt = dt.clamp(0.0, 0.1);
        self.time += dt;
        self.step_badges(dt);
        self.step_marquee(dt);
        self.step_yawn(dt);
        self.step_sleep(dt);
        self.step_lie(dt);
        // After the sleep step: a click or a fast pointer wakes the cat on the
        // frame it happens, rather than a frame later.
        self.step_mouse(dt);
        // A sleeper stops following the pointer and lets its head hang instead.
        // The reference switches over at 0.45 rather than fading, because a
        // head that is half tracking and half nodding looks drunk. Once the cat
        // curls up there is no nod left to do: the curl puts the head down, and
        // the two together over-rotate it into its own chest.
        let nodded = self.sleepiness * (1.0 - self.lie_smooth());
        if self.sleepiness > 0.45 {
            self.yaw.set_target(0.0);
            self.pitch.set_target(0.45 * nodded);
        }
        self.yaw.step(dt, 88.0, 12.0);
        self.pitch.step(dt, 88.0, 12.0);
        self.tilt.step(dt, 70.0, 11.0);
        self.gaze_x.step(dt, 150.0, 18.0);
        self.gaze_y.step(dt, 150.0, 18.0);
        self.hunt.step(dt, 85.0, 16.0);
        self.squash
            .set_target(1.0 - self.hunt.value.clamp(0.0, 1.0) * 0.11);
        self.squash.step(dt, 280.0, 18.0);

        let hunt = self.hunt.value.clamp(0.0, 1.0);
        // The reference advances the wag by `dt * speed` rather than reading it
        // off the clock, which is what keeps a change in speed from snapping the
        // tail to a new angle. 1.85 idle and +2.8 hunting are its own numbers.
        self.tail_phase += dt * (1.85 + hunt * 2.8 - self.sleepiness * 1.1).max(0.5);
        self.aim_paws(dt);
        self.aim_foot(dt);
        self.aim_tail(dt);
        self.aim_body(dt, hunt);

        CatView {
            yaw: self.yaw.value,
            pitch: self.pitch.value,
            tilt: self.tilt.value,
            breath: (self.time * 2.1).sin() * 1.6,
            squash: self.squash.value,
            // A sleeping cat keeps its eyes almost shut; 0.92 is the
            // reference's own closure, and the last 8% is what stops it
            // looking dead. A blink wins when it is deeper - the reference
            // takes the widest closure, it does not stack them. A yawn takes
            // the eyes 96% of the way down, so the mouth is what carries it.
            eye_open: blink_amount(self.time)
                .min(1.0 - self.sleepiness * 0.92)
                .min(1.0 - self.yawn * 0.96),
            yawn: self.yawn,
            hunt,
            gaze_x: self.gaze_x.value,
            gaze_y: self.gaze_y.value,
            tail_phase: self.tail_phase,
            left_paw: self.left_paw.point(),
            right_paw: self.right_paw.point(),
            body_shift_x: self.body_shift_x.value,
            body_tilt: self.body_tilt.value,
            head_offset_y: self.head_offset_y.value,
            ear_twitch: self.ear_twitch.value,
            ear_fold: self.ear_fold.value,
            pupil_scale: self.pupil_scale.value,
            mouse_offset: self.mouse_offset.point(),
            mouse_press_left: self.mouse_press_left.value.clamp(0.0, 1.0),
            mouse_press_right: self.mouse_press_right.value.clamp(0.0, 1.0),
            marquee_phase: self.marquee_phase,
            tail_reach: self.tail_reach.value.clamp(0.0, 1.0),
            tail_tip: self.tail_tip.point(),
            foot_reach: self.foot_reach.value.clamp(0.0, 1.0),
            foot_tip: self.foot_tip.point(),
            lie: self.lie.value.clamp(0.0, 1.0),
        }
    }

    /// Sends each paw to the newest key held on its half, or back to rest.
    fn aim_paws(&mut self, dt: f32) {
        let mouse_recent = self.time - self.last_mouse_move_at < MOUSE_RECENT
            || self.mouse_left_down
            || self.mouse_right_down;
        let offset = self.mouse_offset.point();
        let mouse = MOUSE_CENTER.offset(offset.x, offset.y);
        self.left_paw_on_mouse = false;
        for (side, rest) in PAW_REST.iter().enumerate() {
            let key = self
                .held_at
                .iter()
                .filter(|(key, _)| side_of(**key) == side)
                .max_by(|left, right| left.1.total_cmp(right.1))
                .map(|(key, _)| *key)
                .or_else(|| {
                    let (recent, at) = self.recent[side];
                    recent.filter(|_| self.time - at < TAP_HOLD)
                });
            let target = match key.and_then(keymap::canvas_point) {
                Some(point) => point,
                // Nothing to type and the pointer has just moved: the left paw
                // drops onto the mouse. Only the left - the right one stays
                // where it can reach the board - and only while awake, because
                // a cat falling asleep lets go of it.
                None if side == 0 && mouse_recent && self.sleepiness < 0.3 => {
                    self.left_paw_on_mouse = true;
                    Pt::new(mouse.x + 2.0, mouse.y - 3.0)
                }
                None => *rest,
            };
            let paw = if side == 0 {
                &mut self.left_paw
            } else {
                &mut self.right_paw
            };
            paw.set_target(target);
            paw.step(dt, 360.0, 24.0);
            // Kept even when the paw is on the mouse: the tail is offered the
            // keys nobody is on, and a paw that has just let go of one should
            // not also be reaching for it.
            self.paw_keys[side] = key;
        }
    }

    /// Kicks a hind foot at the third key of a chord.
    ///
    /// The reference hands extra keys out in the order they went down: the first
    /// two to the paws, the third to a hind foot, the fourth to the tail. The
    /// foot takes the oldest key neither paw is on, which is that third one, and
    /// the tail is then left with the fourth.
    ///
    /// A cat with two keys down is typing; a cat with three has run out of
    /// hands, and that is the joke - which is why this only starts at three and
    /// drops the foot the instant the chord does, with no tap-hold grace.
    fn aim_foot(&mut self, dt: f32) {
        /// How many keys it takes to run out of paws.
        const CHORD: usize = 3;
        /// The reference's stiffnesses: the kick arrives a shade slower than
        /// the foot itself travels, so the leg is already out when it extends.
        const REACH: (f32, f32) = (260.0, 22.0);
        const TIP: (f32, f32) = (320.0, 22.0);

        let key = if self.press.held().count() >= CHORD {
            self.held_at
                .iter()
                .filter(|(key, _)| !self.paw_keys.contains(&Some(**key)))
                .min_by(|left, right| left.1.total_cmp(right.1))
                .map(|(key, _)| *key)
        } else {
            None
        };
        self.foot_key = key;
        self.foot_reach
            .set_target(if key.is_some() { 1.0 } else { 0.0 });
        self.foot_reach.step(dt, REACH.0, REACH.1);

        // No bob and no tap-hold: a kick is a stamp, not a caress. A key with no
        // cap to land on still pulls the leg out, but nothing tells it where to
        // go, so it stays tucked.
        let tip = match key.and_then(keymap::canvas_point) {
            Some(point) => point,
            None => FOOT_REST,
        };
        self.foot_tip.set_target(tip);
        self.foot_tip.step(dt, TIP.0, TIP.1);
    }

    /// Sends the tail after a key when the paws and the foot have run out.
    ///
    /// The reference hands extra keys out in the order they went down: the
    /// first two to the paws, the third to a hind foot, the fourth to the tail.
    fn aim_tail(&mut self, dt: f32) {
        /// How many keys it takes to exhaust the paws and the foot's slot.
        const CHORD: usize = 4;
        /// The reference's stiffnesses: the reach arrives crisply, the tip
        /// takes a little longer so the tail bends into the key.
        const REACH: (f32, f32) = (180.0, 24.0);
        const TIP: (f32, f32) = (280.0, 26.0);
        /// The tip bobs this many pixels above the key while it taps.
        const TAP: f32 = 3.0;

        let key = if self.press.held().count() >= CHORD {
            self.held_at
                .iter()
                .filter(|(key, _)| {
                    !self.paw_keys.contains(&Some(**key)) && self.foot_key != Some(**key)
                })
                .min_by(|left, right| left.1.total_cmp(right.1))
                .map(|(key, _)| *key)
        } else {
            None
        };
        self.tail_reach
            .set_target(if key.is_some() { 1.0 } else { 0.0 });
        self.tail_reach.step(dt, REACH.0, REACH.1);

        let mut tip = match key.and_then(keymap::canvas_point) {
            Some(point) => point,
            // A key with no cap to land on - a function key, say - still lifts
            // the tail, but nothing tells it where to go, so it stays home.
            None => TAIL_REST,
        };
        if key.is_some() {
            // The reference nudges the target rather than the tip, so the spring
            // turns the bob into a bounce instead of a shiver.
            tip.y -= (1.0 + (self.time * 18.0).sin()) * TAP;
        }
        self.tail_tip.set_target(tip);
        self.tail_tip.step(dt, TIP.0, TIP.1);
    }

    /// Leans the body towards whichever paw is working, and drops the head to
    /// watch it.
    fn aim_body(&mut self, dt: f32, hunt: f32) {
        let typing = [0, 1].map(|side| self.press.held().any(|key| side_of(key) == side));
        let paw_x = [self.left_paw.point().x, self.right_paw.point().x];
        let (shift, tilt) = if self.left_paw_on_mouse && !typing[1] {
            // Both paws are on the mouse and the board: the reference turns the
            // whole cat towards it, which is also what makes the paw's reach read
            // as a reach rather than as a long arm.
            (-10.0, -0.075)
        } else if self.left_paw_on_mouse {
            (-3.0, (paw_x[1] - 196.0) * 0.0008)
        } else if typing[0] || typing[1] {
            let resting = 184.0f32;
            let average = (if typing[0] { paw_x[0] } else { resting }
                + if typing[1] { paw_x[1] } else { resting })
                * 0.5;
            ((average - resting) * 0.14, (average - resting) * 0.0011)
        } else {
            (0.0, 0.0)
        };
        self.body_shift_x.set_target(shift.clamp(-16.0, 16.0));
        self.body_tilt.set_target(tilt.clamp(-0.12, 0.12));
        self.head_offset_y.set_target(if typing[0] || typing[1] {
            3.5
        } else {
            // A cat that is falling asleep lets its head sink as well as bend -
            // until it curls up, which lowers the whole head instead.
            hunt * 10.5 + self.sleepiness * 5.0 * (1.0 - self.lie_smooth())
        });
        // The ears keep folding while the cat curls. The reference drops the
        // fold for its classic skins because its sleeping shape folds them a
        // different way; this rig has no such shape, and ears left upright on a
        // sleeping cat read as a cat that is only pretending.
        self.ear_fold
            .set_target(self.sleepiness * 0.25 - hunt * 0.18);
        self.ear_twitch.set_target(0.0);
        self.pupil_scale.set_target(1.0);
        self.body_shift_x.step(dt, 140.0, 18.0);
        self.body_tilt.step(dt, 140.0, 18.0);
        self.head_offset_y.step(dt, 180.0, 19.0);
        self.ear_twitch.step(dt, 320.0, 16.0);
        self.ear_fold.step(dt, 120.0, 16.0);
        self.pupil_scale.step(dt, 120.0, 16.0);
        self.press.fade(dt);
    }
}

/// 0 for the paw on the viewer's left, 1 for the other.
///
/// The whole layout is decided by this one predicate, so a paw and the keycaps
/// it belongs to cannot disagree about which half is which.
pub fn side_of(key: PhysicalKey) -> usize {
    if keymap::prefers_viewer_left_paw(key) {
        0
    } else {
        1
    }
}

/// 1 with the lids open, dipping to 0 for `BLINK_CLOSED` once a period.
pub fn blink_amount(time: f32) -> f32 {
    let phase = time.rem_euclid(BLINK_PERIOD);
    if phase >= BLINK_CLOSED {
        return 1.0;
    }
    // Down and back up inside the blink window, so a still frame never catches a
    // half-shut eye for longer than it should.
    let t = phase / BLINK_CLOSED;
    (1.0 - (t * TAU * 0.5).sin()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_climbs_a_column_instead_of_stacking_on_one_spot() {
        // Before the tiers, a second of typing put eight caps inside seventeen
        // pixels of height: each one covered the one behind it, and the burst
        // read as a single slab of white with a smear of labels. The column is
        // the fix, so this measures that the caps actually separate.
        let mut motion = Motion::new();
        for _ in 0..10 {
            motion.key_down(PhysicalKey::K0);
            motion.update(0.1);
        }
        let badges = motion.badges();
        // Four is the column's capacity; the fifth key retired the first cap.
        assert_eq!(badges.len(), 4, "{badges:?}");

        let mut ys: Vec<f32> = badges.iter().map(|badge| badge.position.y).collect();
        ys.sort_by(f32::total_cmp);
        let span = ys[ys.len() - 1] - ys[0];
        assert!(
            span > 35.0,
            "the burst only spans {span} canvas pixels, a cap is 22 tall: {ys:?}"
        );
        for pair in ys.windows(2) {
            let gap = pair[1] - pair[0];
            assert!(
                gap > 4.0,
                "two caps sit {gap} apart and cover each other: {ys:?}"
            );
        }
    }

    #[test]
    fn a_pause_puts_the_next_cap_back_at_the_bottom() {
        // The column is sized from the caps in the air, not from a counter that
        // keeps climbing: ten seconds of typing must not leave the next single
        // keypress spawning a cap up by the cat's ears.
        let mut motion = Motion::new();
        for _ in 0..12 {
            motion.key_down(PhysicalKey::K0);
            motion.update(0.1);
        }
        for _ in 0..40 {
            motion.update(0.1);
        }
        assert!(motion.badges().is_empty(), "the caps should have faded");
        motion.key_down(PhysicalKey::K0);
        let badge = motion.badges().first().expect("one cap");
        let anchor = keymap::canvas_point(PhysicalKey::K0).expect("K0 on the board");
        assert!(
            (badge.position.y - (anchor.y - 26.0)).abs() < 1e-3,
            "a lone cap started at {} instead of {}",
            badge.position.y,
            anchor.y - 26.0
        );
    }

    #[test]
    fn a_spring_settles_on_its_target() {
        let mut spring = Spring::new(0.0);
        spring.set_target(10.0);
        for _ in 0..240 {
            spring.step(1.0 / 60.0, 88.0, 12.0);
        }
        assert!((spring.value - 10.0).abs() < 0.05, "{spring:?}");
        assert!(spring.velocity.abs() < 0.5, "{spring:?}");
    }

    #[test]
    fn a_press_sends_the_paw_towards_its_key() {
        let mut motion = Motion::new();
        // K0 is drawn on the viewer's left, so the viewer-left paw takes it.
        // The board is turned to face the cat, which puts the layout table's
        // last digits on the side the first ones are written on.
        motion.key_down(PhysicalKey::K0);
        // Long enough for the spring to arrive, short enough that the key is
        // still held.
        let mut view = motion.update(1.0 / 60.0);
        for _ in 0..40 {
            view = motion.update(1.0 / 60.0);
        }
        let target = keymap::canvas_point(PhysicalKey::K0).expect("K0 is on the board");
        assert!(
            (view.left_paw.x - target.x).abs() < 12.0,
            "left paw at {:?}, key at {target:?}",
            view.left_paw
        );
        // The right paw is not on that half and stays at rest.
        assert!((view.right_paw.x - PAW_REST[1].x).abs() < 2.0);
        motion.key_up(PhysicalKey::K0);
    }

    #[test]
    fn the_paw_that_moves_is_the_one_whose_half_was_pressed() {
        let mut motion = Motion::new();
        // A sits on the viewer's right on the drawn board, so it is the
        // viewer-right paw that has to travel.
        motion.key_down(PhysicalKey::A);
        for _ in 0..40 {
            motion.update(1.0 / 60.0);
        }
        let target = keymap::canvas_point(PhysicalKey::A).expect("A is on the board");
        let right = motion.update(1.0 / 60.0).right_paw;
        assert!((right.x - target.x).abs() < 12.0, "{right:?} vs {target:?}");
    }

    #[test]
    fn a_release_lets_the_paw_go_home() {
        let mut motion = Motion::new();
        motion.key_down(PhysicalKey::K);
        for _ in 0..30 {
            motion.update(1.0 / 60.0);
        }
        motion.key_up(PhysicalKey::K);
        // Past the tap window, then long enough for the spring.
        for _ in 0..120 {
            motion.update(1.0 / 60.0);
        }
        let view = motion.update(1.0 / 60.0);
        assert!((view.right_paw.x - PAW_REST[1].x).abs() < 3.0, "{view:?}");
        assert!(motion.press().is_empty());
    }

    #[test]
    fn a_held_key_stays_lit_and_a_released_one_fades() {
        let mut motion = Motion::new();
        motion.key_down(PhysicalKey::A);
        motion.update(1.0 / 60.0);
        motion.update(1.0 / 60.0);
        assert_eq!(motion.press().glow(PhysicalKey::A), 1.0);
        motion.key_up(PhysicalKey::A);
        for _ in 0..60 {
            motion.update(1.0 / 60.0);
        }
        assert_eq!(motion.press().glow(PhysicalKey::A), 0.0);
    }

    /// The backlight runs whether or not anyone is typing, and the reference's
    /// own rate is 0.42 of the board a second.
    #[test]
    fn the_sweep_creeps_across_the_board_at_rest() {
        let mut motion = Motion::new();
        for _ in 0..60 {
            motion.update(1.0 / 60.0);
        }
        let phase = motion.update(0.0).marquee_phase;
        assert!(
            (phase - 0.42).abs() < 0.02,
            "swept {phase} of the board in a second"
        );
    }

    /// A chord is what fans the light out: five keys held pushes the sweep from
    /// 0.42 towards 0.82, and the spring means it gets there over a few frames
    /// rather than in one.
    #[test]
    fn a_chord_of_keys_speeds_the_sweep_up() {
        let mut idle = Motion::new();
        let mut typing = Motion::new();
        for key in [
            PhysicalKey::A,
            PhysicalKey::S,
            PhysicalKey::D,
            PhysicalKey::F,
            PhysicalKey::G,
        ] {
            typing.key_down(key);
        }
        for _ in 0..45 {
            idle.update(1.0 / 60.0);
            typing.update(1.0 / 60.0);
        }
        let (idle, typing) = (
            idle.update(0.0).marquee_phase,
            typing.update(0.0).marquee_phase,
        );
        assert!(
            typing > idle * 1.2,
            "a chord swept {typing} against {idle} at rest"
        );
        // Just over half the extra speed, because the spring has to arrive.
        assert!(typing < 0.75 * 0.75, "the chord overshot at {typing}");
    }

    /// The sweep is a loop: it never reads as a value the painter would have to
    /// clamp, however long the session runs.
    #[test]
    fn the_sweep_wraps_instead_of_growing() {
        let mut motion = Motion::new();
        for _ in 0..60 * 30 {
            motion.update(1.0 / 60.0);
        }
        let phase = motion.update(0.0).marquee_phase;
        assert!((0.0..1.0).contains(&phase), "phase ran to {phase}");
    }

    /// The sleep state is invisible at 60fps for over a minute, so the one
    /// place it can be checked is here: quiet long enough and the cat nods off,
    /// eyes, ears and all; press a key and it is awake again almost at once.
    #[test]
    fn a_quiet_cat_falls_asleep_and_a_key_wakes_it() {
        let mut motion = Motion::new();
        let mut asleep_at = None;
        for step in 0..60 * 110 {
            motion.update(1.0 / 60.0);
            if motion.sleepiness() > 0.97 {
                asleep_at = Some(step as f32 / 60.0);
                break;
            }
        }
        let asleep_at = asleep_at.expect("the cat never fell asleep");
        // 45 seconds of quiet, then a 35 second ramp.
        assert!(
            (45.0..90.0).contains(&asleep_at),
            "fell asleep at {asleep_at}s"
        );

        let view = motion.update(1.0 / 60.0);
        assert!(view.eye_open < 0.2, "eyes still open at {}", view.eye_open);
        // This far gone the cat has stopped sitting: the curl has taken over
        // from the nod, so the head is level again - the shape of this sleep is
        // the ball, not the droop.
        assert!(view.lie > 0.9, "the cat never curled up: {}", view.lie);
        assert!(
            view.pitch < 0.05,
            "the head is still nodding on a curled cat, at {}",
            view.pitch
        );
        assert!(
            view.ear_fold > 0.2,
            "ears are still up on a sleeping cat, at {}",
            view.ear_fold
        );
        assert!(
            !motion.sparkles().is_empty(),
            "no sleep z off a sleeping cat"
        );

        motion.key_down(PhysicalKey::A);
        for _ in 0..45 {
            motion.update(1.0 / 60.0);
        }
        assert!(
            motion.sleepiness() < 0.05,
            "still asleep {} of the way through a key press",
            motion.sleepiness()
        );
        assert!(
            motion.update(0.0).lie < 0.1,
            "the cat stayed curled after being woken: {}",
            motion.lie.value
        );
    }

    /// The two halves of falling asleep, in order: the cat nods off first, ears
    /// folding and head hanging, and only curls up once the nod has had its
    /// time. A curl that started with the nod would swallow the whole approach.
    #[test]
    fn the_cat_nods_before_it_curls() {
        let mut motion = Motion::new();
        let mut drowsy = None;
        for _ in 0..60 * 110 {
            let view = motion.update(1.0 / 60.0);
            if motion.sleepiness() >= 0.60 {
                drowsy = Some(view);
                break;
            }
        }
        let view = drowsy.expect("the cat never got drowsy");
        assert!(view.lie < 0.05, "the curl started early, at {}", view.lie);
        assert!(
            view.ear_fold > 0.1,
            "the ears did not fold: {}",
            view.ear_fold
        );
        assert!(
            view.head_offset_y > 2.0,
            "the head did not sink: {}",
            view.head_offset_y
        );
        assert!(view.pitch > 0.2, "the head did not bend: {}", view.pitch);
    }

    #[test]
    fn a_quiet_cat_yawns_before_it_falls_asleep() {
        let mut motion = Motion::new();
        let mut peak_yawn = 0.0f32;
        let mut opened_at = None;
        let mut eyes_at_peak = 1.0f32;
        for step in 0..60 * 60 {
            let view = motion.update(1.0 / 60.0);
            if view.yawn > peak_yawn {
                peak_yawn = view.yawn;
                eyes_at_peak = view.eye_open;
            }
            if opened_at.is_none() && view.yawn > 0.5 {
                opened_at = Some(step as f32 / 60.0);
            }
        }
        let opened_at = opened_at.expect("the cat never yawned");
        // Forty-two seconds of quiet, then a two-and-a-third second yawn: well
        // clear of the sleep ramp that starts at forty-five.
        assert!((41.0..45.0).contains(&opened_at), "yawned at {opened_at}s");
        assert!(
            (peak_yawn - 1.0).abs() < 0.05,
            "the mouth only opened to {peak_yawn}"
        );
        assert!(
            eyes_at_peak < 0.1,
            "the eyes stayed open through a yawn, at {eyes_at_peak}"
        );
        // If the yawn has not finished by then, the sleep ramp has started.
        assert!(
            motion.sleepiness() > 0.2,
            "never got sleepy, at {}",
            motion.sleepiness()
        );
    }

    #[test]
    fn a_cat_left_alone_all_evening_yawns_only_the_once() {
        let mut motion = Motion::new();
        let mut openings = 0;
        let mut before = 0.0;
        for _ in 0..60 * 180 {
            let view = motion.update(1.0 / 60.0);
            if before < 0.5 && view.yawn >= 0.5 {
                openings += 1;
            }
            before = view.yawn;
        }
        // `hasYawnedThisIdle` is what stops a cat that has been alone for three
        // minutes from yawning every time it comes round.
        assert_eq!(openings, 1, "yawned {openings} times in three minutes");
    }

    /// A cat that is woken and then left alone again goes through the whole
    /// ritual a second time: what stops the repeat is the activity, not the
    /// count.
    #[test]
    fn a_cat_woken_and_left_alone_again_yawns_again() {
        let mut motion = Motion::new();
        let mut openings = 0;
        let mut before = 0.0;
        let mut typing_at = 0;
        for frame in 0..60 * 300 {
            // Type once every fifty seconds: long enough for the cat to yawn
            // each time, short enough that the loop covers five of them.
            if frame % (60 * 50) == 0 {
                typing_at += 1;
                motion.key_down(PhysicalKey::A);
                motion.key_up(PhysicalKey::A);
            }
            let view = motion.update(1.0 / 60.0);
            if before < 0.5 && view.yawn >= 0.5 {
                openings += 1;
            }
            before = view.yawn;
        }
        assert!(typing_at >= 6);
        assert_eq!(openings, 6, "yawned {openings} times over six silences");
    }

    #[test]
    fn a_key_pressed_mid_yawn_shuts_the_mouth() {
        let mut motion = Motion::new();
        let mut caught = false;
        for _ in 0..60 * 50 {
            if motion.update(1.0 / 60.0).yawn > 0.9 {
                caught = true;
                break;
            }
        }
        assert!(caught, "never reached a full yawn");

        motion.key_down(PhysicalKey::A);
        for _ in 0..9 {
            motion.update(1.0 / 60.0);
        }
        // A sixth of a second at the reference's six-a-second decay.
        assert!(motion.yawn() < 0.05, "mouth still at {}", motion.yawn());

        // And it stays shut while the typing continues.
        for _ in 0..60 {
            motion.key_down(PhysicalKey::S);
            motion.key_up(PhysicalKey::S);
            assert!(motion.update(1.0 / 60.0).yawn < 0.05);
        }
    }

    #[test]
    fn a_tap_still_moves_the_paw_after_the_release() {
        let mut motion = Motion::new();
        // Enter is drawn at the far left of the board and belongs to that paw.
        motion.key_down(PhysicalKey::Enter);
        motion.key_up(PhysicalKey::Enter);
        for _ in 0..8 {
            motion.update(1.0 / 60.0);
        }
        let target = keymap::canvas_point(PhysicalKey::Enter).expect("Enter is on the board");
        let view = motion.update(1.0 / 60.0);
        assert!(
            (view.left_paw.x - target.x).abs() < 40.0,
            "{:?} vs {target:?}",
            view.left_paw
        );
    }

    #[test]
    fn a_moving_pointer_puts_the_left_paw_on_the_mouse() {
        let mut motion = Motion::new();
        // A pointer crossing most of the canvas in a second: travelling, but
        // slower than the hunt threshold, so the only thing it asks for is the
        // paw on the mouse.
        for step in 0..60 {
            motion.look_normalized(step as f32 * 0.02 - 0.6, 0.0);
            motion.update(1.0 / 60.0);
        }
        let view = motion.update(1.0 / 60.0);
        assert!(motion.left_paw_on_mouse, "the paw stayed off the mouse");
        assert!(
            (view.left_paw.x - MOUSE_CENTER.x).abs() < 12.0,
            "left paw at {:?}, mouse at {MOUSE_CENTER:?}",
            view.left_paw
        );
        // The mouse leans away from the direction of travel, so the paw is not
        // pinned to the resting spot the painter draws the mouse at.
        assert!(view.mouse_offset.x.abs() > 0.2, "{:?}", view.mouse_offset);
    }

    #[test]
    fn a_still_pointer_leaves_both_paws_at_rest() {
        let mut motion = Motion::new();
        for _ in 0..120 {
            motion.look_normalized(0.0, 0.0);
            motion.update(1.0 / 60.0);
        }
        let view = motion.update(1.0 / 60.0);
        assert!(
            !motion.left_paw_on_mouse,
            "a parked pointer grabbed the paw"
        );
        assert!((view.left_paw.x - PAW_REST[0].x).abs() < 3.0, "{view:?}");
        assert!(view.mouse_offset.x.abs() < 0.5, "{:?}", view.mouse_offset);
    }

    #[test]
    fn a_flick_turns_the_cat_into_a_hunter() {
        let mut motion = Motion::new();
        // The whole −1…1 range in four tenths of a second: the reference's
        // "pointer is prey" speed, well past 460 canvas pixels per second.
        for step in 0..24 {
            motion.look_normalized((step as f32 / 24.0) * 2.0 - 1.0, 0.0);
            motion.update(1.0 / 60.0);
        }
        let view = motion.update(1.0 / 60.0);
        assert!(view.hunt > 0.05, "hunt stayed at {}", view.hunt);
    }

    #[test]
    fn a_click_sinks_the_button_and_releases_it() {
        let mut motion = Motion::new();
        motion.update(1.0 / 60.0);
        motion.set_mouse_buttons(true, false);
        for _ in 0..10 {
            motion.update(1.0 / 60.0);
        }
        let pressed = motion.update(1.0 / 60.0);
        assert!(pressed.mouse_press_left > 0.5, "{pressed:?}");
        assert_eq!(pressed.mouse_press_right, 0.0);
        // A click is an edge, not a state: the same report twice must not sink
        // the button a second time.
        motion.set_mouse_buttons(true, false);
        assert!(
            (motion.update(1.0 / 60.0).mouse_press_left - pressed.mouse_press_left).abs() < 0.2
        );
        motion.set_mouse_buttons(false, false);
        for _ in 0..60 {
            motion.update(1.0 / 60.0);
        }
        assert!(motion.update(1.0 / 60.0).mouse_press_left < 0.1);
    }

    #[test]
    fn the_tail_keeps_wagging_instead_of_snapping() {
        // The wag rate follows `hunt`, so a phase derived from the clock jumps by
        // `elapsed * change in rate` whenever the cat settles. Ten seconds in,
        // that is most of a whole cycle in one frame - the tail flicked instead
        // of swayed. The phase has to advance by `dt * rate` and nothing else.
        let mut motion = Motion::new();
        let dt = 1.0 / 30.0;
        motion.look_normalized(0.0, 0.0);
        let mut previous = motion.update(dt).tail_phase;
        for frame in 0..90 {
            // Seven frames of the pointer sprinting, eight of it standing still.
            // The wag rate follows `hunt`, so this is the pattern that used to
            // snap the tail clean off its current angle.
            if frame % 15 < 7 {
                let x = if frame % 2 == 0 { -1.0 } else { 1.0 };
                motion.look_normalized(x, 0.0);
            } else {
                motion.look_normalized(0.5, 0.0);
            }
            let phase = motion.update(dt).tail_phase;
            let advance = phase - previous;
            assert!(
                advance > 0.0 && advance < dt * 6.0,
                "frame {frame} advanced {advance} radians in one step"
            );
            previous = phase;
        }
    }

    /// A chord of keys, two on each paw's half, so each paw has a key of its own
    /// and the tail is left with the oldest one.
    fn chord(motion: &mut Motion) {
        for key in [
            PhysicalKey::A,
            PhysicalKey::K,
            PhysicalKey::S,
            PhysicalKey::L,
        ] {
            motion.key_down(key);
        }
    }

    #[test]
    fn a_chord_of_four_keys_sends_the_tail_past_the_foot() {
        let mut motion = Motion::new();
        chord(&mut motion);
        let mut view = motion.update(1.0 / 60.0);
        for _ in 0..120 {
            view = motion.update(1.0 / 60.0);
        }
        assert!(
            view.tail_reach > 0.9,
            "the tail stayed at {}",
            view.tail_reach
        );

        // Both paws took a key and the foot took the oldest one, so the tail is
        // left with the second oldest: K, because the paws take the newest key
        // on each half and the foot takes what is oldest after that.
        let spare = keymap::canvas_point(PhysicalKey::K).expect("K is on the board");
        let drift =
            ((view.tail_tip.x - spare.x).powi(2) + (view.tail_tip.y - spare.y).powi(2)).sqrt();
        // The tip bobs a few pixels above the cap while it taps, so it is never
        // exactly on it.
        assert!(drift < 7.0, "the tip ended {drift} away from the spare key");
    }

    #[test]
    fn three_keys_kick_the_hind_foot_at_the_oldest_one() {
        // The foot is the answer to a chord the paws cannot cover, so it takes
        // the oldest key neither paw is on - the third one to go down.
        let mut motion = Motion::new();
        for key in [PhysicalKey::A, PhysicalKey::K, PhysicalKey::S] {
            motion.key_down(key);
        }
        let mut view = motion.update(1.0 / 60.0);
        for _ in 0..120 {
            view = motion.update(1.0 / 60.0);
        }
        assert!(
            view.foot_reach > 0.9,
            "the foot stayed tucked at {}",
            view.foot_reach
        );
        let target = keymap::canvas_point(PhysicalKey::A).expect("A is on the board");
        let drift =
            ((view.foot_tip.x - target.x).powi(2) + (view.foot_tip.y - target.y).powi(2)).sqrt();
        // A kick has no bob: it lands on the cap and stays there.
        assert!(drift < 2.0, "the foot landed {drift} away from A");
    }

    #[test]
    fn three_keys_are_the_foot_business_and_not_the_tails() {
        // The paws hold the first two keys and the foot kicks the third, so
        // three keys must not wake the tail up: a tail that reacted here would
        // be reacting to something the cat cannot see.
        let mut motion = Motion::new();
        for key in [PhysicalKey::A, PhysicalKey::K, PhysicalKey::S] {
            motion.key_down(key);
        }
        let mut view = motion.update(1.0 / 60.0);
        for _ in 0..120 {
            view = motion.update(1.0 / 60.0);
        }
        assert!(
            view.tail_reach < 0.02,
            "the tail reached {}",
            view.tail_reach
        );
    }

    #[test]
    fn the_foot_goes_back_under_the_haunch_when_the_keys_let_go() {
        let mut motion = Motion::new();
        for key in [PhysicalKey::A, PhysicalKey::K, PhysicalKey::S] {
            motion.key_down(key);
        }
        for _ in 0..120 {
            motion.update(1.0 / 60.0);
        }
        for key in [PhysicalKey::A, PhysicalKey::K, PhysicalKey::S] {
            motion.key_up(key);
        }
        let mut view = motion.update(1.0 / 60.0);
        for _ in 0..60 {
            view = motion.update(1.0 / 60.0);
        }
        assert!(
            view.foot_reach < 0.05,
            "the foot was still out at {}",
            view.foot_reach
        );
        let home = ((view.foot_tip.x - FOOT_REST.x).powi(2)
            + (view.foot_tip.y - FOOT_REST.y).powi(2))
        .sqrt();
        assert!(home < 3.0, "the foot came back to {home} pixels from home");
    }

    #[test]
    fn the_tail_goes_back_to_its_own_curve_when_the_keys_let_go() {
        // Held down, the tail is at full reach; let go, and it has to travel back
        // rather than snap. Half a second is long enough for the spring.
        let mut motion = Motion::new();
        chord(&mut motion);
        for _ in 0..120 {
            motion.update(1.0 / 60.0);
        }
        for key in [
            PhysicalKey::A,
            PhysicalKey::K,
            PhysicalKey::S,
            PhysicalKey::L,
        ] {
            motion.key_up(key);
        }
        let mut view = motion.update(1.0 / 60.0);
        for _ in 0..60 {
            view = motion.update(1.0 / 60.0);
        }
        assert!(
            view.tail_reach < 0.05,
            "the tail was still out at {}",
            view.tail_reach
        );
        let home = ((view.tail_tip.x - TAIL_REST.x).powi(2)
            + (view.tail_tip.y - TAIL_REST.y).powi(2))
        .sqrt();
        assert!(home < 6.0, "the tip came back to {home} pixels from home");
    }
}
