//! The cat, drawn from code.
//!
//! Every shape here is a port of a `CatRenderer.hpp` routine, kept in the same
//! draw order and with the same constants, so the two can be compared line by
//! line and the result is recognisably the same animal rather than an
//! interpretation of one. What changes is only the shape of the output: a list of
//! filled polygons with a palette tone, instead of GDI+ calls.
//!
//! The pose comes in as a [`CatView`]; nothing here advances time.

use crate::geom::{self, Poly, Pt};
use crate::keymap::{KEYBOARD_UNITS, PhysicalKey, ROW_COUNT, deck_point, keycaps};
use crate::palette::{Palette, Tone};
use crate::physics::{Badge, CatView, MOUSE_CENTER, Press, Sparkle};

/// One filled polygon, ready to be tessellated by the render layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub tone: Tone,
    pub outline: Poly,
    pub indices: Vec<[u16; 3]>,
    /// Per-vertex position down the body gradient, when the part is the body of a
    /// gradient coat. Solid parts leave this empty and sample one swatch.
    pub ramp_t: Vec<f32>,
    /// Explicit per-vertex uv, when the part is cut from a region of the texture
    /// other than a swatch — a keycap legend. Takes precedence over `ramp_t` and
    /// over `tone`, because a glyph cannot be described as a colour.
    pub uv: Vec<[f32; 2]>,
    /// Multiplier on the part's alpha. Everything the cat is made of is solid;
    /// only the things that fade — a floating key badge, a sparkle — need this.
    pub opacity: f32,
}

impl Part {
    fn solid(tone: Tone, mut outline: Poly) -> Option<Self> {
        let indices = geom::triangulate(&mut outline);
        (!indices.is_empty()).then_some(Self {
            tone,
            outline,
            indices,
            ramp_t: Vec::new(),
            uv: Vec::new(),
            opacity: 1.0,
        })
    }

    /// A part sampled from the texture by uv rather than by swatch: a legend
    /// quad, whose four corners name the corners of a glyph cell.
    fn textured(tone: Tone, corners: [Pt; 4], uv: [[f32; 2]; 4]) -> Option<Self> {
        Self::quad(tone, corners, uv)
    }

    /// A four-cornered shape with one uv per corner: a legend quad, or one band
    /// of the sweep's light.
    ///
    /// Triangulated here rather than by the ear clipper, because a quad has a
    /// triangulation of its own and going through the clipper would lose track
    /// of which uv belongs to which corner - the sweep's bands can be thin
    /// enough that two of their corners sit within a texel of each other, and a
    /// colour recovered by nearest corner would land on the wrong one.
    fn quad(tone: Tone, corners: [Pt; 4], uv: [[f32; 2]; 4]) -> Option<Self> {
        let mut twice_area = 0.0;
        for index in 0..4 {
            let a = corners[index];
            let b = corners[(index + 1) % 4];
            twice_area += a.x * b.y - b.x * a.y;
        }
        // A band that has collapsed to a line is not worth a drawable.
        if twice_area.abs() < 0.1 {
            return None;
        }
        Some(Self {
            tone,
            outline: corners.to_vec(),
            indices: vec![[0, 1, 2], [0, 2, 3]],
            ramp_t: Vec::new(),
            uv: uv.to_vec(),
            opacity: 1.0,
        })
    }

    /// A flat fill sampled from one point in the texture that is not a swatch:
    /// the sweep's tables, where a colour is looked up rather than named.
    fn sampled(tone: Tone, mut outline: Poly, uv: [f32; 2]) -> Option<Self> {
        let indices = geom::triangulate(&mut outline);
        if indices.is_empty() {
            return None;
        }
        let uv = vec![uv; outline.len()];
        Some(Self {
            tone,
            outline,
            indices,
            ramp_t: Vec::new(),
            uv,
            opacity: 1.0,
        })
    }

    /// A part painted from a column of the texture that runs top to bottom, with
    /// each vertex's uv placed by its height between `start` and `end`.
    ///
    /// This is how a colour-point leg gets its dip: the gradient is baked as a
    /// strip of the texture and the leg samples one point of it per vertex, so
    /// the panel's own filtering supplies everything in between.
    fn graded(
        tone: Tone,
        mut outline: Poly,
        start: f32,
        end: f32,
        uv: ([f32; 2], [f32; 2]),
    ) -> Option<Self> {
        let indices = geom::triangulate(&mut outline);
        if indices.is_empty() {
            return None;
        }
        let span = (end - start).max(1.0);
        let eased: Vec<f32> = outline
            .iter()
            .map(|point| ((point.y - start) / span).clamp(0.0, 1.0))
            .collect();
        Some(Self {
            tone,
            uv: eased
                .iter()
                .map(|t| [uv.0[0], uv.0[1] + (uv.1[1] - uv.0[1]) * t])
                .collect(),
            outline,
            indices,
            ramp_t: Vec::new(),
            opacity: 1.0,
        })
    }

    /// A part whose colour runs down a gradient: `ramp_t` is filled from each
    /// vertex's height between `top` and `bottom`, after the outline has been
    /// normalised so every index still names the right point.
    fn shaded(tone: Tone, mut outline: Poly, top: f32, bottom: f32) -> Option<Self> {
        let indices = geom::triangulate(&mut outline);
        if indices.is_empty() {
            return None;
        }
        let span = (bottom - top).max(1.0);
        let ramp_t = outline
            .iter()
            .map(|point| ((point.y - top) / span).clamp(0.0, 1.0))
            .collect();
        Some(Self {
            tone,
            outline,
            indices,
            ramp_t,
            uv: Vec::new(),
            opacity: 1.0,
        })
    }
}

/// The seat of the cat: where the body meets the keyboard, in canvas pixels.
const SEAT: Pt = Pt::new(184.0, 226.0);
/// The head's resting centre. The reference keeps this fixed while the body
/// anchor moves, which is why the neck stretches rather than the head bobbing.
const HEAD_REST_Y: f32 = 126.0;

/// What curling up does to the body: the reference's rig flattens it by 42%,
/// widens it by 3% and settles the whole cat ten pixels down the board.
///
/// The flattening and the sinking carry over untouched. The widening does not:
/// the reference gets its width from the sleep silhouette it builds out of its
/// own torso curves, which is a shape this rig does not have - it has a pear
/// thirteen percent narrower than the head it carries. Three percent on a pear
/// that narrow leaves a short thin cat rather than a ball, so the same job is
/// done here at ten.
const LIE_SQUASH: f32 = 0.42;
const LIE_WIDEN: f32 = 0.10;
const LIE_SINK: f32 = 10.0;

/// How far the head drops as the cat curls, and how far to the left.
///
/// The reference drops it sixty, which puts a chin that starts a hundred pixels
/// above the seat down on the paws. This rig carries a head much larger than its
/// torso, so sixty buries the face in the middle of the ball and leaves the ears
/// as the only thing above it. A third of that lands the chin on the paws with
/// the face still at the front of the shape, which is what the curl is for.
const LIE_HEAD_DROP: f32 = 40.0;
const LIE_HEAD_LEFT: f32 = 4.0;

/// How far the cat has curled up, eased.
fn curl(view: &CatView) -> f32 {
    crate::physics::smoothstep(view.lie)
}

/// The size the reference sets a legend at, in the pixels of its own three
/// hundred and sixty wide canvas: a single character at 5.2 and a word at 3.9
/// (`CatRenderer.hpp:375`), both of them the font's em.
const LEGEND_POINT: f32 = 5.2;
const LEGEND_POINT_WORD: f32 = 3.9;

/// How much of its em a capital reaches in the reference's face, `Segoe UI
/// Bold`. It is what turns the two sizes above into the height of a letter.
const SEGOE_CAP_RATIO: f32 = 0.716;

/// The reference builds its deck turned to face the cat, and draws the legends
/// turned with it: `RotateTransform(180 + 3)` before every label, so that a
/// legend is upright from the cat's seat. From the viewer's side of the panel
/// that reads upside down - `SPACE` comes out as `ƎƆAꟼ` - which is the look the
/// reference ships. Set this to `false` to have the deck print the other way
/// up instead; nothing else changes.
const LEGENDS_FACE_THE_CAT: bool = true;

/// Draws one frame. The order of the returned parts is the draw order.
///
/// `badges` are the keycaps in the air; they are drawn last so nothing the cat
/// does can cover the thing that just explained what was typed.
pub fn paint(
    palette: &Palette,
    view: &CatView,
    press: &Press,
    badges: &[Badge],
    sparkles: &[Sparkle],
) -> Vec<Part> {
    let head = Head::new(view);
    let body = Body::new(view);
    let mut parts = Vec::new();

    push_mouse(&mut parts, view);
    push_keyboard(&mut parts, palette, press, view);
    // A tail that is only wagging belongs behind the cat, where its hip is; one
    // that has reached over the board - or wrapped itself round a sleeping cat -
    // has to be drawn last, or the belly would swallow it. The reference
    // switches at the same thresholds.
    if !tail_in_front(view) {
        push_tail(&mut parts, view);
    }
    push_ears(&mut parts, &head, view);
    push_body(&mut parts, palette, &head, &body, view);
    push_hind_paws(&mut parts, &body, view);
    push_hind_foot(&mut parts, &body, view);
    push_eyes(&mut parts, &head, view);
    push_face(&mut parts, palette, &head, view);
    push_whiskers(&mut parts, &head);
    push_front_legs(&mut parts, palette, &body, view);
    if tail_in_front(view) {
        push_tail(&mut parts, view);
    }
    push_badges(&mut parts, badges);
    push_sparkles(&mut parts, sparkles);
    parts
}

/// Whether the tail has left its idle curve far enough to be drawn in front:
/// either because it is reaching for a key, or because the cat has curled up
/// and wrapped it round itself.
///
/// The curl's threshold is much lower than the reference's. Its tail sits
/// behind the cat until it is nearly wrapped, which is invisible there because
/// the reference's wrap is drawn over its own torso; this rig's wrap has to
/// cross the belly, so it has to come in front as soon as it starts moving -
/// otherwise it slides out of sight and pops back a third of a second later.
fn tail_in_front(view: &CatView) -> bool {
    view.tail_reach > 0.05 || view.lie > 0.05
}

struct Head {
    center: Pt,
    tilt: f32,
    yaw: f32,
    pitch: f32,
}

impl Head {
    fn new(view: &CatView) -> Self {
        // Curling up lowers the head rather than tilting it: it comes down and
        // forward, which is what turns the sitting silhouette into a ball with a
        // face on the front of it.
        let lie = curl(view);
        Self {
            center: Pt::new(
                SEAT.x + view.tilt * 36.0 + view.yaw * 7.5 + view.body_shift_x
                    - lie * LIE_HEAD_LEFT,
                HEAD_REST_Y
                    + view.pitch * 4.8
                    + view.breath * 1.1
                    + view.head_offset_y
                    + lie * LIE_HEAD_DROP,
            ),
            tilt: view.tilt,
            yaw: view.yaw * 0.50,
            pitch: view.pitch * 0.36,
        }
    }

    /// A point in the head's own frame, rolled by the tilt.
    fn local(&self, x: f32, y: f32) -> Pt {
        let (sin, cos) = self.tilt.sin_cos();
        Pt::new(
            self.center.x + x * cos - y * sin,
            self.center.y + x * sin + y * cos,
        )
    }

    /// A point at `(dx, dy)` from `origin`, turned by the head's roll.
    ///
    /// GDI+ drew the face inside a translated, rotated transform stack, so every
    /// offset the reference writes in face space is a rolled offset. The
    /// projection above already carries the roll for a point on the sphere; this
    /// carries it for a point beside one.
    fn at(&self, origin: Pt, dx: f32, dy: f32) -> Pt {
        let (sin, cos) = self.tilt.sin_cos();
        Pt::new(
            origin.x + dx * cos - dy * sin,
            origin.y + dx * sin + dy * cos,
        )
    }

    /// The sphere projection the reference uses to fake volume: `x` and `z` turn
    /// with the yaw, `y` and `z` then tilt with the pitch.
    fn project(&self, x: f32, y: f32, z: f32) -> Pt {
        let (yaw_sin, yaw_cos) = self.yaw.sin_cos();
        let x1 = x * yaw_cos + z * yaw_sin;
        let z1 = -x * yaw_sin + z * yaw_cos;
        let (pitch_sin, pitch_cos) = self.pitch.sin_cos();
        let y2 = y * pitch_cos + z1 * pitch_sin;
        let (sin, cos) = self.tilt.sin_cos();
        Pt::new(
            self.center.x + x1 * cos - y2 * sin,
            self.center.y + x1 * sin + y2 * cos,
        )
    }
}

struct Body {
    seat: Pt,
    /// Horizontal stretch: a squashed body widens as it flattens.
    sx: f32,
    sy: f32,
    tilt: f32,
    /// How far the cat has curled up, which shortens whatever is tucked under it.
    lie: f32,
}

impl Body {
    fn new(view: &CatView) -> Self {
        // Two things flatten the body: the squash of a hunting crouch, and the
        // curl of a cat going to sleep. They multiply rather than add, so a
        // curled cat that was crouching on its way in still ends up a ball.
        let lie = curl(view);
        let sy = view.squash * (1.0 - lie * LIE_SQUASH);
        Self {
            // The cat also settles ten pixels down the board as it curls, which
            // is what keeps a shorter cat sitting on the deck rather than
            // floating above its back edge.
            seat: SEAT.offset(0.0, lie * LIE_SINK),
            sx: (1.0 + (1.0 - view.squash) * 0.55) * (1.0 + lie * LIE_WIDEN),
            sy,
            tilt: view.body_tilt,
            lie,
        }
    }

    fn point(&self, x: f32, y: f32) -> Pt {
        let rx = x * self.sx;
        let ry = y * self.sy;
        let (sin, cos) = self.tilt.sin_cos();
        Pt::new(
            self.seat.x + rx * cos - ry * sin,
            self.seat.y + rx * sin + ry * cos,
        )
    }

    fn ellipse(&self, center: (f32, f32), rx: f32, ry: f32) -> Poly {
        geom::ellipse(Pt::new(0.0, 0.0), rx, ry)
            .into_iter()
            .map(|point| self.point(center.0 + point.x, center.1 + point.y))
            .collect()
    }
}

fn push_body(parts: &mut Vec<Part>, palette: &Palette, head: &Head, body: &Body, view: &CatView) {
    let outline = body_outline(head, body, view);

    let top = head.center.y - 30.0;
    let bottom = body.seat.y + 16.0;

    if matches!(
        palette.appearance().coat,
        crate::palette::CoatTheme::Siamese
    ) {
        // The Siamese coat carries a warm rim so the cream body still reads
        // against a white wallpaper. Stroking the closed silhouette would create
        // a self-intersecting outline that ear clipping fills in, so the rim is
        // the same outline scaled up a hair and drawn underneath: only the sliver
        // outside the fill survives.
        let rim = scale_about_center(&outline, 1.035);
        if let Some(part) = Part::solid(Tone::Outline, rim) {
            parts.push(part);
        }
    }

    if let Some(part) = Part::shaded(Tone::Body, outline.clone(), top, bottom) {
        parts.push(part);
    }

    if matches!(
        palette.appearance().coat,
        crate::palette::CoatTheme::Siamese
    ) {
        // The seal-point face: the mask that makes the cat read as a Siamese at
        // all. The reference feathers it with a radial gradient; a flat ellipse
        // keeps the same silhouette, and the gradient is on the list of things
        // this build does not do yet.
        let mask = {
            let mut ring = Vec::new();
            let points = geom::ellipse(Pt::new(0.0, 1.0), 30.0, 27.5);
            for point in points {
                ring.push(head.local(point.x, point.y));
            }
            ring
        };
        if let Some(part) = Part::solid(Tone::EarTail, mask) {
            parts.push(part);
        }
    }

    if palette.appearance().coat.patterned() {
        // The reference clips the marks with the silhouette it just filled; the
        // outline is still in hand here, so it is the clip.
        push_coat_marks(parts, palette, head, body, &outline);
    }
}

/// The stripes and patches of the two patterned coats.
///
/// Every mark is projected the way the reference projects it: head marks go
/// through the sphere (or straight onto the skull plane for the brow), body
/// marks through the body's squash and tilt, so a turning head carries its
/// stripes with it. Then the result is clipped to the silhouette - the reference
/// relies on `SetClip` for that, and the shorthair's belly patch is more than
/// twice the area of the cat, so without the clip it would paint the deck.
fn push_coat_marks(
    parts: &mut Vec<Part>,
    palette: &Palette,
    head: &Head,
    body: &Body,
    silhouette: &[Pt],
) {
    let coat = palette.appearance().coat;
    let marks = match coat {
        crate::palette::CoatTheme::Shorthair => crate::coat_patterns::SHORTHAIR,
        crate::palette::CoatTheme::OrangeWhite => crate::coat_patterns::ORANGE_WHITE,
        _ => return,
    };

    for mark in marks {
        let placed: Vec<Pt> = mark
            .points
            .iter()
            .map(|(x, y)| coat_mark_point(mark, coat, head, body, *x, *y))
            .collect();

        let shape = if mark.width > 0.0 {
            geom::stroke(&placed, mark.width)
        } else {
            placed
        };
        for loop_ in geom::clip(&shape, silhouette) {
            if let Some(part) = Part::solid(mark.tone, loop_) {
                parts.push(part);
            }
        }
    }
}

/// One mark point, in canvas pixels.
///
/// The reference's `coatMarkPoint`: a head mark is a point on the skull sphere,
/// so its depth is the sphere's own and only the brow marks - drawn on the flat
/// forehead - skip the projection. The orange-and-white cat wears its cap on a
/// dome, the shorthair its stripes on a plane.
fn coat_mark_point(
    mark: &crate::coat_patterns::Mark,
    coat: crate::palette::CoatTheme,
    head: &Head,
    body: &Body,
    x: f32,
    y: f32,
) -> Pt {
    if !mark.head {
        return body.point(x, y);
    }
    if mark.skull {
        return head.local(x, y);
    }
    let depth = if matches!(coat, crate::palette::CoatTheme::OrangeWhite) {
        const DOME_X: f32 = 46.0;
        const DOME_Y: f32 = 40.0;
        let inside = 1.0 - x * x / (DOME_X * DOME_X) - y * y / (DOME_Y * DOME_Y);
        29.6 * inside.max(0.0).sqrt()
    } else {
        27.5
    };
    head.project(x, y, depth)
}

/// The cat's silhouette: one closed path that is head and body together, so a
/// turning head does not open a seam at the neck.
///
/// Split out from [`push_body`] because the coat marks need it as a clip, and
/// because a test wants to ask whether a mark fell outside it.
fn body_outline(head: &Head, body: &Body, view: &CatView) -> Poly {
    let cheek_shift = view.yaw * 3.0;
    let crown_drop = view.pitch * 2.0;
    let left_cheek_x = -42.5 + cheek_shift * 0.4;
    let right_cheek_x = 42.5 + cheek_shift * 0.4;

    let crown = head.local(cheek_shift * 0.2, -30.0 + crown_drop);
    let right_cheek = head.local(right_cheek_x, 5.0);
    let left_cheek = head.local(left_cheek_x, 5.0);
    let right_hip = body.point(49.0, -14.0);
    // The seat line sits a few pixels into the deck rather than exactly on its
    // back edge: the deck's edge slopes, so the cat would otherwise float above
    // the left corner of it.
    let right_bottom = body.point(24.0, 16.0);
    let left_bottom = body.point(-24.0, 16.0);
    let left_hip = body.point(-49.0, -14.0);
    let belly = view.breath * 0.5;

    let mut outline = vec![crown];
    geom::cubic(
        &mut outline,
        crown,
        head.local(26.0 + cheek_shift * 0.3, -30.0 + crown_drop),
        head.local(right_cheek_x + 1.5, -14.0),
        right_cheek,
    );
    geom::cubic(
        &mut outline,
        right_cheek,
        head.local(right_cheek_x - 2.5, 24.0),
        body.point(51.5, -48.0 + belly),
        right_hip,
    );
    geom::cubic(
        &mut outline,
        right_hip,
        body.point(47.0, 5.0),
        body.point(36.0, 12.0),
        right_bottom,
    );
    outline.push(left_bottom);
    geom::cubic(
        &mut outline,
        left_bottom,
        body.point(-36.0, 12.0),
        body.point(-47.0, 5.0),
        left_hip,
    );
    geom::cubic(
        &mut outline,
        left_hip,
        body.point(-51.5, -48.0 + belly),
        head.local(left_cheek_x + 2.5, 24.0),
        left_cheek,
    );
    geom::cubic(
        &mut outline,
        left_cheek,
        head.local(left_cheek_x - 1.5, -14.0),
        head.local(-26.0 + cheek_shift * 0.3, -30.0 + crown_drop),
        crown,
    );
    outline
}

/// Scales a closed outline about its bounding-box centre.
fn scale_about_center(outline: &[Pt], factor: f32) -> Poly {
    let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
    let (mut min_y, mut max_y) = (f32::MAX, f32::MIN);
    for point in outline {
        min_x = min_x.min(point.x);
        max_x = max_x.max(point.x);
        min_y = min_y.min(point.y);
        max_y = max_y.max(point.y);
    }
    let center = Pt::new((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
    outline
        .iter()
        .map(|point| {
            Pt::new(
                center.x + (point.x - center.x) * factor,
                center.y + (point.y - center.y) * factor,
            )
        })
        .collect()
}

fn push_ears(parts: &mut Vec<Part>, head: &Head, view: &CatView) {
    for sign in [-1.0f32, 1.0] {
        // The reference swings each tip about its base by one angle, so a folded
        // ear leans in and gets shorter instead of sliding sideways. The flick
        // is the reference's own 0.045 rad per unit, amplified tenfold: at the
        // reference's gain a key press moves a tip 0.2px, which is nothing on a
        // 360px canvas.
        let angle = sign * (0.06 + view.ear_fold * 0.34) + view.ear_twitch * 0.45;
        let inner_base = head.project(sign * 9.0, -16.0, 0.0);
        let outer_base = head.project(sign * 35.0, -5.0, -2.0);
        let tip = head.project(
            sign * 24.5 + angle.sin() * 32.0,
            -20.0 - angle.cos() * 32.0,
            -3.0,
        );
        let tip_left = Pt::new(tip.x - sign * 3.8, tip.y + 2.8);
        let tip_right = Pt::new(tip.x + sign * 3.8, tip.y + 3.2);

        let mut outline = vec![inner_base];
        geom::quad(
            &mut outline,
            inner_base,
            Pt::new(
                (inner_base.x + tip_left.x) * 0.5 - sign * 1.5,
                (inner_base.y + tip_left.y) * 0.5 - 2.0,
            ),
            tip_left,
        );
        geom::quad(
            &mut outline,
            tip_left,
            Pt::new(tip.x, tip.y - 2.2),
            tip_right,
        );
        geom::quad(
            &mut outline,
            tip_right,
            Pt::new(
                (outer_base.x + tip_right.x) * 0.5 + sign * 2.5,
                (outer_base.y + tip_right.y) * 0.5 - 2.0,
            ),
            outer_base,
        );
        if let Some(part) = Part::solid(Tone::EarTail, outline) {
            parts.push(part);
        }
    }
}

/// The two tucked hind paws under the seat. The reference drops the right one
/// as soon as the hind foot comes out from under the haunch, because the leg is
/// drawn out of that same spot and the two would overlap.
fn push_hind_paws(parts: &mut Vec<Part>, body: &Body, view: &CatView) {
    let foot_out = view.foot_reach > 0.35;
    for (index, center) in [(-26.5, 8.5), (26.5, 8.5)].into_iter().enumerate() {
        // Index 1 is the paw on the side the foot kicks from.
        if index == 1 && foot_out {
            continue;
        }
        if let Some(part) = Part::solid(Tone::Paw, body.ellipse(center, 8.5, 5.5)) {
            parts.push(part);
        }
        // The reference lifts the bottom edge of each haunch with a 7.5px arc,
        // feathered to 58% so it separates the paw from the belly without
        // drawing a hard ring around it.
        let rim: Poly = (0..=12)
            .map(|step| {
                let angle = 0.25 + (std::f32::consts::PI - 0.5) * step as f32 / 12.0;
                body.point(center.0 + 7.5 * angle.cos(), center.1 + 7.5 * angle.sin())
            })
            .collect();
        if let Some(part) = Part::solid(Tone::HindRim, geom::stroke(&rim, 1.3)) {
            parts.push(part);
        }
    }
}

/// The hind foot, kicked at the third key of a chord.
///
/// The reference draws it as a quadratic limb that tapers from 15px at the hip
/// to 12px at the paw, with a rounded paw on the end and a crease down one edge
/// where it crosses the haunch. Its rest point is under the haunch itself, which
/// is why the leg only exists while the foot is on its way somewhere - at rest
/// there is nothing to draw that the haunch does not already cover.
fn push_hind_foot(parts: &mut Vec<Part>, body: &Body, view: &CatView) {
    /// How the reference draws the curve: 14 segments, tapering widths.
    const STEPS: usize = 14;
    const ROOT_WIDTH: f32 = 15.0;
    const TIP_WIDTH: f32 = 12.0;

    let reach = view.foot_reach.clamp(0.0, 1.0);
    if reach <= 0.03 {
        return;
    }

    // The hip is the right haunch, on the same side as the paw that just went
    // away to make room for it.
    let hip = body.point(26.0, 2.0);
    let target = view.foot_tip;
    // The leg bows up and out of the haunch instead of running straight there;
    // the reference offsets the midpoint by (10, -8), scaled by the kick.
    let mid = Pt::new(
        (hip.x + target.x) * 0.5 + 10.0 * reach,
        (hip.y + target.y) * 0.5 - 8.0 * reach,
    );

    let mut near: Poly = Poly::with_capacity(STEPS + 1);
    let mut far: Poly = Poly::with_capacity(STEPS + 1);
    for step in 0..=STEPS {
        let t = step as f32 / STEPS as f32;
        let point = geom::quad_at(hip, mid, target, t);
        let dx = 2.0 * (1.0 - t) * (mid.x - hip.x) + 2.0 * t * (target.x - mid.x);
        let dy = 2.0 * (1.0 - t) * (mid.y - hip.y) + 2.0 * t * (target.y - mid.y);
        let length = (dx * dx + dy * dy).sqrt().max(0.001);
        let half = (ROOT_WIDTH + (TIP_WIDTH - ROOT_WIDTH) * t) * 0.5;
        let (nx, ny) = (-dy / length * half, dx / length * half);
        near.push(Pt::new(point.x + nx, point.y + ny));
        far.push(Pt::new(point.x - nx, point.y - ny));
    }

    // A limb is a ribbon, not a stroke: the contract's stroke has one width, and
    // a hind leg that did not taper would read as a hose.
    let mut limb = near.clone();
    limb.extend(far.iter().rev().copied());
    if let Some(part) = Part::solid(Tone::Body, limb) {
        parts.push(part);
    }
    let paw = TIP_WIDTH * 0.58;
    if let Some(part) = Part::solid(Tone::Paw, geom::ellipse(target, paw, paw * 0.85)) {
        parts.push(part);
    }
    // One edge only, and not all the way down: the leg has to melt into the
    // haunch at one end and into its own paw at the other.
    let edge = &near[2..(STEPS as f32 * 0.68) as usize];
    if let Some(part) = Part::solid(Tone::Crease, geom::stroke(edge, 1.35)) {
        parts.push(part);
    }
}

fn push_eyes(parts: &mut Vec<Part>, head: &Head, view: &CatView) {
    // How much of the eye the lid has not covered. The reference never squashes
    // the iris to reach a half-shut eye: it clips the full ellipse to a band
    // that is anchored on the lower rim and shrinks downward as the lid falls.
    // At full sleep the band is still 8% tall, which is exactly the thin lime
    // line a sleeping KuroCat shows.
    let open = view.eye_open.clamp(0.0, 1.0);
    if open <= 0.0 {
        return;
    }
    for sign in [-1.0f32, 1.0] {
        let center = head.project(sign * 17.2, -2.0, 27.5);
        let rx = 12.0 + view.hunt * 1.1;
        let ry = 10.8 + view.hunt * 1.8;
        let lid = center.y - ry + 2.0 * ry * (1.0 - open);

        if let Some(part) = Part::solid(Tone::Iris, geom::ellipse_below(center, rx, ry, lid)) {
            parts.push(part);
        }

        // The pupil morphs from a vertical slit to a round boba pupil, which is
        // what makes the hunt read as a hunt rather than as a bigger eye. A
        // press widens it a little further for the same reason. No cap against
        // the eye: the lid is what cuts it, here and in the reference.
        let scale = (1.0 + view.hunt * 0.24) * view.pupil_scale;
        let slit_w = 5.0 * scale;
        let slit_h = 13.5 * scale.min(1.12);
        let round = 18.8;
        let pupil_w = slit_w + (round - slit_w) * view.hunt;
        let pupil_h = slit_h + (round - slit_h) * view.hunt;
        let pupil_center = Pt::new(
            center.x + view.gaze_x * (4.2 - view.hunt * 1.2),
            center.y + view.gaze_y * (3.6 - view.hunt),
        );
        if let Some(part) = Part::solid(
            Tone::Pupil,
            geom::ellipse_below(pupil_center, pupil_w * 0.5, pupil_h * 0.5, lid),
        ) {
            parts.push(part);
        }

        if view.hunt > 0.25 {
            let glint = 1.4 + view.hunt * 0.8;
            let spot = Pt::new(
                pupil_center.x - pupil_w * 0.22,
                pupil_center.y - pupil_h * 0.22,
            );
            if let Some(part) =
                Part::solid(Tone::Sparkle, geom::ellipse_below(spot, glint, glint, lid))
            {
                parts.push(part);
            }
        }
    }
}

/// Three curved lines per side, projected on the same sphere as the face so they
/// bow away from the cheek as the head turns.
/// The nose and the closed mouth, and the open mouth of a yawn.
///
/// The first two are gated on the coat the way the reference gates them: only
/// the Siamese's skin entry sets `nose` and `mouth`, so the other three coats
/// have never had anything below the eyes, and drawing a borrowed nose on them
/// would not be a port of anything. The yawn is drawn whatever the coat is,
/// because every cat yawns.
fn push_face(parts: &mut Vec<Part>, palette: &Palette, head: &Head, view: &CatView) {
    if matches!(
        palette.appearance().coat,
        crate::palette::CoatTheme::Siamese
    ) {
        push_muzzle(parts, head, view.yawn);
    }
    if view.yawn > 0.03 {
        push_yawn(parts, palette, head, view.yawn.clamp(0.0, 1.0));
    }
}

fn push_muzzle(parts: &mut Vec<Part>, head: &Head, yawn: f32) {
    let nose = head.project(0.0, 8.2, 29.0);
    let (left, top) = (head.at(nose, -2.3, -1.1), head.at(nose, 0.0, -1.6));
    let (right, under) = (head.at(nose, 2.3, -1.1), head.at(nose, 0.0, 1.5));
    let mut outline = vec![left];
    geom::quad(&mut outline, left, top, right);
    geom::quad(&mut outline, right, head.at(nose, 1.8, 0.6), under);
    geom::quad(&mut outline, under, head.at(nose, -1.8, 0.6), left);
    if let Some(part) = Part::solid(Tone::Nose, outline) {
        parts.push(part);
    }

    // Two arcs meeting at the middle. The reference hides this one the moment
    // the jaw is open far enough for the yawn to take over, which is what keeps
    // a mouth line from cutting across an open mouth.
    if yawn >= 0.15 {
        return;
    }
    let left = head.project(-4.2, 12.2, 28.4);
    let mid = head.project(0.0, 11.2, 28.8);
    let right = head.project(4.2, 12.2, 28.4);
    let mut spine = vec![left];
    geom::quad(
        &mut spine,
        left,
        head.at(Pt::new((left.x + mid.x) * 0.5, left.y), 0.0, 1.6),
        mid,
    );
    geom::quad(
        &mut spine,
        mid,
        head.at(Pt::new((mid.x + right.x) * 0.5, right.y), 0.0, 1.6),
        right,
    );
    if let Some(part) = Part::solid(Tone::MouthLine, geom::stroke(&spine, 1.05)) {
        parts.push(part);
    }
}

/// The open mouth of a yawn.
///
/// A wide upper lip and a narrower rounded jaw, which is the inverted triangle
/// that reads as a cat rather than as a fish. Everything inside it - the two
/// shadows, the tongue and its marks, the fangs - is clipped to the lip, the
/// way the reference clips them, because all of it is drawn wider than the hole
/// it sits in.
fn push_yawn(parts: &mut Vec<Part>, palette: &Palette, head: &Head, yawn: f32) {
    let center = head.project(0.0, 16.2 + yawn * 2.2, 30.2);
    let rx = 3.0 + yawn * 6.2;
    let ry = 1.6 + yawn * 8.2;
    let at = |dx: f32, dy: f32| head.at(center, dx, dy);

    let mut mouth = vec![at(0.0, -ry * 0.86)];
    geom::cubic(
        &mut mouth,
        at(0.0, -ry * 0.86),
        at(rx * 0.62, -ry * 0.88),
        at(rx * 1.06, -ry * 0.64),
        at(rx * 0.96, -ry * 0.18),
    );
    geom::cubic(
        &mut mouth,
        at(rx * 0.96, -ry * 0.18),
        at(rx * 0.84, ry * 0.34),
        at(rx * 0.42, ry * 0.96),
        at(0.0, ry * 1.02),
    );
    geom::cubic(
        &mut mouth,
        at(0.0, ry * 1.02),
        at(-rx * 0.42, ry * 0.96),
        at(-rx * 0.84, ry * 0.34),
        at(-rx * 0.96, -ry * 0.18),
    );
    geom::cubic(
        &mut mouth,
        at(-rx * 0.96, -ry * 0.18),
        at(-rx * 1.06, -ry * 0.64),
        at(-rx * 0.62, -ry * 0.88),
        at(0.0, -ry * 0.86),
    );

    if let Some(part) = Part::solid(Tone::YawnInner, mouth.clone()) {
        parts.push(part);
    }

    // `FillEllipse(x, y, w, h)` takes a corner and a size, so the centre is half
    // a box in from the corner and the radii are half the box.
    let disc = |cx: f32, cy: f32, ex: f32, ey: f32| -> Poly {
        geom::ellipse(Pt::new(cx, cy), ex, ey)
            .into_iter()
            .map(|point| at(point.x, point.y))
            .collect()
    };
    // `clip` can hand back more than one loop when the subject is cut in two;
    // every one of them is a piece of the same fill, so all of them are drawn.
    let fill = |parts: &mut Vec<Part>, tone: Tone, shape: Poly, opacity: f32| {
        for loop_ in geom::clip(&shape, &mouth) {
            if let Some(mut part) = Part::solid(tone, loop_) {
                part.opacity = opacity;
                parts.push(part);
            }
        }
    };

    fill(
        parts,
        Tone::YawnShadow,
        disc(0.0, -ry * 0.33, rx * 0.54, ry * 0.47),
        1.0,
    );
    fill(
        parts,
        Tone::YawnDeep,
        disc(0.0, -ry * 0.24, rx * 0.34, ry * 0.28),
        1.0,
    );

    // The tongue only appears once the mouth is open past a fifth of the way,
    // and fades in over the next third.
    let tongue = ((yawn - 0.18) / 0.32).clamp(0.0, 1.0);
    if tongue > 0.0 {
        let mut path = vec![at(-rx * 0.72, ry * 0.62)];
        geom::cubic(
            &mut path,
            at(-rx * 0.72, ry * 0.62),
            at(-rx * 0.66, ry * 0.14),
            at(-rx * 0.26, ry * 0.06),
            at(0.0, ry * 0.22),
        );
        geom::cubic(
            &mut path,
            at(0.0, ry * 0.22),
            at(rx * 0.26, ry * 0.06),
            at(rx * 0.66, ry * 0.14),
            at(rx * 0.72, ry * 0.62),
        );
        geom::quad(
            &mut path,
            at(rx * 0.72, ry * 0.62),
            at(0.0, ry * 1.24),
            at(-rx * 0.72, ry * 0.62),
        );
        fill(parts, Tone::Tongue, path, tongue);

        fill(
            parts,
            Tone::TongueTip,
            disc(0.0, ry * 0.28, rx * 0.34, ry * 0.12),
            tongue,
        );

        let groove = geom::stroke(&[at(0.0, ry * 0.22), at(0.0, ry * 0.50)], 0.85);
        fill(parts, Tone::TongueGroove, groove, tongue);

        let mut curl = vec![at(-rx * 0.42, ry * 0.56)];
        geom::quad(
            &mut curl,
            at(-rx * 0.42, ry * 0.56),
            at(0.0, ry * 0.42),
            at(rx * 0.42, ry * 0.56),
        );
        fill(parts, Tone::TongueGroove, geom::stroke(&curl, 0.95), tongue);

        // The fangs come last, and grow rather than fade: a tooth that appeared
        // translucent would read as a highlight instead of a tooth.
        let scale = ((yawn - 0.28) / 0.32).clamp(0.0, 1.0);
        if scale > 0.0 {
            let upper_y = -ry * 0.68;
            let upper_len = (2.1 + yawn * 1.9) * scale;
            let upper_half = (0.95 + yawn * 0.42) * scale;
            let lower_y = ry * 0.84;
            let lower_len = (1.4 + yawn * 1.2) * scale;
            let lower_half = (0.78 + yawn * 0.30) * scale;
            for sign in [-1.0f32, 1.0] {
                let (fx, half) = (sign * rx * 0.26, upper_half);
                fill(
                    parts,
                    Tone::Fang,
                    vec![
                        at(fx - half, upper_y - 0.8),
                        at(fx + half, upper_y - 0.8),
                        at(fx - sign * 0.18, upper_y + upper_len),
                    ],
                    1.0,
                );

                let (fx, half) = (sign * rx * 0.42, lower_half);
                fill(
                    parts,
                    Tone::Fang,
                    vec![
                        at(fx - half, lower_y + 0.8),
                        at(fx + half, lower_y + 0.8),
                        at(fx - sign * 0.12, lower_y - lower_len),
                    ],
                    1.0,
                );
            }
        }
    }

    // The rim again, darker on a dark coat so the mouth still reads as a hole:
    // the reference tests the body's luminance for this, at a quarter.
    let body = palette.rgba(Tone::Body).0;
    let luma = 0.299 * body[0] as f32 + 0.587 * body[1] as f32 + 0.114 * body[2] as f32;
    let rim = if luma < 63.0 {
        Tone::YawnRimDark
    } else {
        Tone::YawnRimLight
    };
    // Drawn as an open path whose last point - which the mouth's own outline
    // repeats as its first - is dropped first: `stroke` turns a path into one
    // polygon, and a path that closes on itself becomes a ring whose hole the
    // fill swallows, so a closed rim would cover the whole mouth. Half a pixel
    // of gap at the top of the lip is invisible, a filled mouth is not.
    let mut rim_path = mouth.clone();
    rim_path.pop();
    if let Some(part) = Part::solid(rim, geom::stroke(&rim_path, 1.0)) {
        parts.push(part);
    }
}

fn push_whiskers(parts: &mut Vec<Part>, head: &Head) {
    const ROWS: [(f32, f32, f32); 3] = [(10.5, 36.5, 8.8), (14.2, 37.8, 14.2), (18.0, 35.5, 19.6)];

    for sign in [-1.0f32, 1.0] {
        for (root_y, tip_x, tip_y) in ROWS {
            let start = head.project(sign * 24.0, root_y, 23.0);
            let end = head.project(sign * tip_x, tip_y, 14.0);
            let control = Pt::new((start.x + end.x) * 0.5, (start.y + end.y) * 0.5 - 0.8);
            let mut spine = vec![start];
            geom::quad(&mut spine, start, control, end);
            if let Some(part) = Part::solid(Tone::Whisker, geom::stroke(&spine, 1.05)) {
                parts.push(part);
            }
        }
    }
}

fn push_tail(parts: &mut Vec<Part>, view: &CatView) {
    let wag_a = view.tail_phase.sin() * (8.0 + view.hunt * 5.5);
    let wag_b = (view.tail_phase * 1.3).cos() * (6.0 + view.hunt * 4.5);
    let drop = view.hunt * 14.0;

    // A curled cat's tail has travelled with its seat, and then leaves its own
    // curve entirely to wrap around the front of the ball.
    let lie = curl(view);
    let seat = SEAT.offset(0.0, lie * LIE_SINK);

    // How far the tail has left its own wag to go and press a key, and where it
    // is heading. The reference blends between the two curves by that fraction
    // rather than driving the idle curve from the key: the wag is what the tail
    // does, and the reach is a detour from it.
    let reach = view.tail_reach.clamp(0.0, 1.0);
    let target = view.tail_tip;

    let mut root = Pt::new(seat.x + 34.0, seat.y - 6.0);
    let mut control_a = Pt::new(
        seat.x + 64.0 + 12.0 * reach,
        seat.y + 2.0 + wag_a * 0.35 + drop * 0.4 - 18.0 * reach,
    );
    let idle_b = Pt::new(
        seat.x + 66.0 + wag_b * 0.4,
        seat.y - 26.0 + wag_a * 0.7 + drop,
    );
    // Where the curve ends with the cat sitting up and the wag at rest, which
    // is [`crate::physics::TAIL_REST`] - the point the reach is measured from.
    let idle_tip = Pt::new(
        seat.x + 91.0 + wag_b * 0.5,
        seat.y - 30.0 + wag_a * 0.85 + drop,
    );
    // The bend and the tip travel; the root and the first control point stay
    // where the hip is, which is what keeps the tail rooted while it stretches.
    let mut control_b = Pt::new(
        idle_b.x + (target.x + 24.0 - idle_b.x) * reach,
        idle_b.y + (target.y - 30.0 - idle_b.y) * reach,
    );
    let mut tip = Pt::new(
        idle_tip.x + (target.x - idle_tip.x) * reach,
        idle_tip.y + (target.y - idle_tip.y) * reach,
    );

    // Asleep, the tail sweeps round the front and wraps the ball. Every point
    // of the wrap is written without the wag, so the mix also puts the wag to
    // rest - a tail that kept swishing while wrapped would not be asleep.
    //
    // The wrap runs just under the seat line rather than well below it: the
    // stroke is eleven wide, so a curve a few pixels past the body's own bottom
    // edge tucks the tail against the belly and still shows a band of it over
    // the keycaps. Set any lower and the band peels away from the body, leaving
    // a sliver of keyboard showing through the gap.
    if lie > 0.0 {
        let sleep_wag = (view.tail_phase * 0.6).sin() * 2.0;
        let wrap = [
            Pt::new(seat.x + 40.0, seat.y + 4.0),
            Pt::new(seat.x + 54.0, seat.y + 16.0),
            Pt::new(seat.x + 16.0, seat.y + 24.0),
            Pt::new(seat.x - 24.0, seat.y + 14.0 + sleep_wag),
        ];
        for (point, to) in [&mut root, &mut control_a, &mut control_b, &mut tip]
            .into_iter()
            .zip(wrap)
        {
            point.x += (to.x - point.x) * lie;
            point.y += (to.y - point.y) * lie;
        }
    }

    let mut spine = vec![root];
    geom::cubic(&mut spine, root, control_a, control_b, tip);
    if let Some(part) = Part::solid(Tone::EarTail, geom::stroke(&spine, 11.0)) {
        parts.push(part);
    }
    // The reference strokes this curve with a round cap, so the tail ends in a
    // hemisphere. Our stroker leaves a flat end, which at this size shows up as a
    // notch — the tail looked bitten off. A disc the width of the stroke restores
    // the cap the reference draws for free.
    if let Some(part) = Part::solid(Tone::EarTail, geom::ellipse(tip, 5.5, 5.5)) {
        parts.push(part);
    }
}

fn push_front_legs(parts: &mut Vec<Part>, palette: &Palette, body: &Body, view: &CatView) {
    let paws = [view.left_paw, view.right_paw];
    for (index, sign) in [-1.0f32, 1.0].into_iter().enumerate() {
        let paw = paws[index];
        // A paw that has not left its rest position is not reaching for anything,
        // and the reference draws that differently: a whole leg standing on the
        // board, which the creases only outline. Drawing the thick reaching arm
        // at rest buried it inside the body and left the cat looking like it had
        // no front legs at all.
        let rest = crate::physics::PAW_REST[index];
        let travelled = ((paw.x - rest.x).powi(2) + (paw.y - rest.y).powi(2)).sqrt();
        if travelled < 6.0 {
            push_tucked_leg(parts, palette, body, sign);
            continue;
        }

        let shoulder = shoulder_point(body, sign);
        // The paw is wherever the keyboard spring put it, which is the whole
        // point of the spring: a cat whose paws sat still while it typed would
        // look like it was watching someone else work.
        //
        // The elbow hangs away from the body on the outside and tucks in on the
        // inside: the reference nudges the control point six pixels one way for
        // the left arm and four the other for the right, which is the asymmetry
        // of two arms coming off one chest.
        let elbow = Pt::new(
            (shoulder.x + paw.x) * 0.5 + if sign < 0.0 { -6.0 } else { 4.0 },
            (shoulder.y + paw.y) * 0.5 - 6.0,
        );
        push_limb(parts, shoulder, elbow, paw, 19.0, 13.5);
    }
}

/// The same part, drawn at a fraction of its alpha.
fn faded(mut part: Part, alpha: f32) -> Part {
    part.opacity *= alpha;
    part
}

/// Where a reaching arm leaves the shoulder, in canvas pixels: twenty out from
/// the seat and forty-nine up, which is the top of the chest.
fn shoulder_point(body: &Body, sign: f32) -> Pt {
    body.point(sign * 20.0, -49.0)
}

/// Where a resting leg starts: eighteen out and thirty up.
///
/// Lower than the shoulder on purpose. The reference's build carries the pair as
/// `idleTopX` / `idleTopDY`, and its own screenshots put the creases there - just
/// under the chest, a third of the way up the body, not at the shoulder the
/// reaching arm uses.
fn idle_leg_top(body: &Body, sign: f32) -> Pt {
    body.point(sign * 18.0, -30.0)
}

/// The resting front leg: a leg-shaped silhouette with a paw at the bottom and a
/// crease down each side.
///
/// The reference draws this as a closed shape (down the outside, round the paw,
/// back up the inside), fills it with the leg colour, lays a rounded cuff over
/// the bottom in the paw colour, and only then strokes the two creases. The
/// fill is invisible on a black cat, which is why this build could get away with
/// creases alone - but on the colour points the cuff is the dark sock the
/// reference gives the Siamese, and on the tabbies it is a white one, so a coat
/// without it is a coat with no paws at all.
fn push_tucked_leg(parts: &mut Vec<Part>, palette: &Palette, body: &Body, sign: f32) {
    // A curled cat's front legs are under its chest, where they cannot be seen.
    // The reference fades them out as the curl takes hold rather than moving
    // them, so the last thing visible is a leg dissolving into the ball.
    let fade = 1.0 - crate::physics::smoothstep((body.lie - 0.48) / 0.30);
    if fade < 0.01 {
        return;
    }

    let top = idle_leg_top(body, sign);
    // Both legs stand on the same line: it is the board under them, not the
    // body. The reference lifts that line with the curl so the paws do not sink
    // through the ball on the way down.
    let deck = (idle_leg_top(body, -1.0).y.max(idle_leg_top(body, 1.0).y) + 14.0)
        .max(body.seat.y + 12.0 + body.lie * 12.0);
    let bottom = Pt::new(body.seat.x + sign * 16.0, deck);
    let middle = (top.y + bottom.y) * 0.5;

    let mut leg = Poly::new();
    let outer_top = Pt::new(top.x + sign * 8.5, top.y);
    let outer_bottom = Pt::new(bottom.x + sign * 7.5, bottom.y - 1.0);
    let inner_top = Pt::new(top.x - sign * 7.0, top.y + 4.0);
    let inner_bottom = Pt::new(bottom.x - sign * 6.0, bottom.y - 1.0);
    leg.push(outer_top);
    geom::quad(
        &mut leg,
        outer_top,
        Pt::new(top.x + sign * 9.5, middle),
        outer_bottom,
    );
    geom::quad(
        &mut leg,
        outer_bottom,
        Pt::new(bottom.x + sign * 7.0, bottom.y + 5.2),
        Pt::new(bottom.x + sign * 0.8, bottom.y + 5.2),
    );
    geom::quad(
        &mut leg,
        Pt::new(bottom.x + sign * 0.8, bottom.y + 5.2),
        Pt::new(bottom.x - sign * 6.2, bottom.y + 5.2),
        inner_bottom,
    );
    geom::quad(
        &mut leg,
        inner_bottom,
        Pt::new(top.x - sign * 6.5, middle),
        inner_top,
    );

    // A tabby's legs are white, so its leg shape has to be painted; a black or
    // colour-point cat's are its own coat, and the reference leaves those
    // unpainted because a gradient fill is the only way to match the body there.
    // Three coats, three fills: a pointed cat's leg is dipped, a tabby's is
    // white, and a black cat's is its own body - so the last of them is left
    // unpainted, because a fill there would only leave a seam where the two
    // blacks nearly match.
    let dipped = palette.sock_gradient().and_then(|uv| {
        let start = top.y + (bottom.y - top.y) * 0.42;
        Part::graded(Tone::Paw, leg.clone(), start, bottom.y + 5.2, uv)
    });
    let white_leg = palette.legs_are_white().then(|| leg.clone());
    if let Some(part) = dipped.or_else(|| white_leg.and_then(|shape| Part::solid(Tone::Paw, shape)))
    {
        parts.push(faded(part, fade));
    }

    // The paw at the bottom of the leg. The reference dips its colour-point
    // coats in a gradient and puts a solid tip under that; this rig has no
    // gradient to spend on a leg, so the dip is a soft halo with a solid tip
    // inside it. On every other coat both are the leg's own colour, which is
    // why a black cat's paws are only its creases.
    let tip = Pt::new(bottom.x, bottom.y - 1.0);
    if let Some(part) = Part::solid(Tone::Paw, geom::ellipse(tip, 7.2, 5.8)) {
        parts.push(faded(part, fade));
    }

    for (from, control, to) in [
        (outer_top, Pt::new(top.x + sign * 9.5, middle), outer_bottom),
        (inner_top, Pt::new(top.x - sign * 6.5, middle), inner_bottom),
    ] {
        let mut line = Poly::new();
        // The quad appends from its second sample onwards, so the start has to
        // be written in or the crease begins a few pixels below the chest.
        line.push(from);
        geom::quad(&mut line, from, control, to);
        if let Some(part) = Part::solid(Tone::Crease, geom::stroke(&line, 1.45)) {
            parts.push(faded(part, fade));
        }
    }
}

/// A reaching arm: a quadratic spine from the shoulder to the paw, tapering from
/// nineteen pixels at the shoulder to thirteen at the wrist, closed with a round
/// cap and finished with the paw itself.
///
/// The reference builds this the same way and strokes one edge afterwards; a
/// constant-width capsule - which is what stood here before - reads as a pipe
/// glued to the cat rather than an arm.
fn push_limb(parts: &mut Vec<Part>, shoulder: Pt, elbow: Pt, paw: Pt, start_w: f32, end_w: f32) {
    const STEPS: usize = 14;
    let mut left: Poly = Poly::new();
    let mut right: Poly = Poly::new();
    for step in 0..=STEPS {
        let t = step as f32 / STEPS as f32;
        let point = geom::quad_at(shoulder, elbow, paw, t);
        let dx = 2.0 * (1.0 - t) * (elbow.x - shoulder.x) + 2.0 * t * (paw.x - elbow.x);
        let dy = 2.0 * (1.0 - t) * (elbow.y - shoulder.y) + 2.0 * t * (paw.y - elbow.y);
        let length = (dx * dx + dy * dy).sqrt().max(0.001);
        let half = (start_w + (end_w - start_w) * t) * 0.5;
        left.push(Pt::new(
            point.x - dy / length * half,
            point.y + dx / length * half,
        ));
        right.push(Pt::new(
            point.x + dy / length * half,
            point.y - dx / length * half,
        ));
    }

    let mut limb: Poly = left.clone();
    limb.extend(right.iter().rev().copied());
    // The shoulder end is rounded off rather than cut flat: the reference closes
    // the ribbon with a curve that reaches one half-width past the shoulder.
    let dx = elbow.x - shoulder.x;
    let dy = elbow.y - shoulder.y;
    let length = (dx * dx + dy * dy).sqrt().max(0.001);
    geom::quad(
        &mut limb,
        *right.first().expect("the ribbon has a shoulder"),
        Pt::new(
            shoulder.x - dx / length * start_w * 0.5,
            shoulder.y - dy / length * start_w * 0.5,
        ),
        *left.first().expect("the ribbon has a shoulder"),
    );
    if let Some(part) = Part::solid(Tone::Body, limb) {
        parts.push(part);
    }
    // The paw is nearly round - wider than it is tall - and it is what makes the
    // arm end in a hand instead of a cut-off tube.
    let radius = end_w * 0.58;
    if let Some(part) = Part::solid(Tone::Paw, geom::ellipse(paw, radius, radius * 0.85)) {
        parts.push(part);
    }

    // One crease, along the edge facing the body, from a little below the
    // shoulder to just above the wrist: a dark paw on a dark coat needs it to
    // separate the two, which is why the reference strokes one on every coat.
    // Whichever edge sits closer to the middle of the cat is the one that crosses
    // the torso, and that is the one that has to be drawn.
    let towards = |points: &Poly| {
        points
            .iter()
            .map(|point| (point.x - SEAT.x).abs())
            .sum::<f32>()
    };
    let edge = if towards(&left) < towards(&right) {
        &left
    } else {
        &right
    };
    let from = 2.min(edge.len().saturating_sub(2));
    let to = ((edge.len() as f32 - 1.0) * 0.68) as usize;
    if to > from + 1 {
        let crease = &edge[from..to];
        if let Some(part) = Part::solid(Tone::Crease, geom::stroke(crease, 1.35)) {
            parts.push(part);
        }
    }
}

/// The mouse the cat keeps beside the board. The reference draws it before the
/// board and before the cat, so both are allowed to overlap it.
fn push_mouse(parts: &mut Vec<Part>, view: &CatView) {
    // A held button sinks the whole mouse rather than denting it: the reference
    // moves the thing it is about to draw and then draws it as usual.
    let press = view.mouse_press_left.max(view.mouse_press_right);
    let sink = press * 1.6;
    let center = MOUSE_CENTER.offset(view.mouse_offset.x, view.mouse_offset.y + sink);
    // Angled the way a mouse sits beside a board that faces the cat.
    const TILT: f32 = 0.22;
    let origin = Pt::new(0.0, 0.0);

    if let Some(part) = Part::solid(
        Tone::Shadow,
        tilted(
            center.offset(0.0, 4.0),
            TILT,
            geom::ellipse(origin, 13.5, 15.5),
        ),
    ) {
        parts.push(part);
    }
    // This pipeline cannot stroke a closed path, so the crisp rim is an ellipse a
    // hair larger than the body with the body filled on top of it.
    if let Some(part) = Part::solid(
        Tone::DeckBase,
        tilted(center, TILT, geom::ellipse(origin, 14.35, 17.35)),
    ) {
        parts.push(part);
    }
    if let Some(part) = Part::solid(
        Tone::KeyFill,
        tilted(center, TILT, geom::ellipse(origin, 13.5, 16.5)),
    ) {
        parts.push(part);
    }
    push_mouse_press(parts, center, TILT, view);
    // The button seam runs from the front edge towards the wheel.
    if let Some(part) = Part::solid(
        Tone::DeckBase,
        tilted(
            center,
            TILT,
            geom::stroke(&[Pt::new(0.0, 16.0), Pt::new(0.0, 1.5)], 1.05),
        ),
    ) {
        parts.push(part);
    }
    // Signature amber scroll wheel, on the half facing away from the cat.
    if let Some(part) = Part::solid(
        Tone::Accent,
        tilted(center, TILT, geom::ellipse(Pt::new(0.0, 6.75), 1.9, 4.25)),
    ) {
        parts.push(part);
    }
}

/// Lights the half of the mouse under a held button.
///
/// The reference clips a rectangle to the body ellipse and fills it; there is no
/// stencil here, so the half ellipse is the same shape traced directly. Its
/// alpha is what makes it read as a glow rather than as a second shell.
fn push_mouse_press(parts: &mut Vec<Part>, center: Pt, tilt: f32, view: &CatView) {
    for (pressed, towards_cat) in [
        (view.mouse_press_left, true),
        (view.mouse_press_right, false),
    ] {
        if pressed <= 0.05 {
            continue;
        }
        let half = if towards_cat { 0.0 } else { 180.0 };
        let outline: Poly = geom::arc(Pt::new(0.0, 0.0), 1.0, half - 90.0, 180.0)
            .into_iter()
            .map(|point| Pt::new(point.x * 13.5, point.y * 16.5))
            .collect();
        if let Some(mut part) = Part::solid(Tone::Accent, tilted(center, tilt, outline)) {
            part.opacity = 0.38 * pressed;
            parts.push(part);
        }
    }
}

/// Rotates a shape built around the origin onto `center`.
fn tilted(center: Pt, angle: f32, local: Poly) -> Poly {
    let (sin, cos) = angle.sin_cos();
    local
        .iter()
        .map(|point| {
            Pt::new(
                center.x + point.x * cos - point.y * sin,
                center.y + point.x * sin + point.y * cos,
            )
        })
        .collect()
}

/// The case that holds the keycaps. The reference insets the case *outwards*
/// from the cap grid by 4% of the deck's depth on the near and far edges, and
/// that rim is what makes the board read as an object instead of a film of caps.
fn deck_quad(inset_u: f32, inset_v: f32, drop: f32) -> Poly {
    rounded_quad(
        [
            deck_point(-inset_u, -inset_v).offset(0.0, drop),
            deck_point(1.0 + inset_u, -inset_v).offset(0.0, drop),
            deck_point(1.0 + inset_u, 1.0 + inset_v).offset(0.0, drop),
            deck_point(-inset_u, 1.0 + inset_v).offset(0.0, drop),
        ],
        5.0,
    )
}

/// Rounds the four corners of a quad. The reference fills a `CGPath` with a
/// corner radius; this pipeline only has polygons, so each corner becomes a
/// quadratic Bézier pulled towards the corner point.
fn rounded_quad(corners: [Pt; 4], radius: f32) -> Poly {
    let mut out = Poly::new();
    for index in 0..4 {
        let corner = corners[index];
        let previous = corners[(index + 3) % 4];
        let next = corners[(index + 1) % 4];
        let entry = towards(corner, previous, radius);
        let exit = towards(corner, next, radius);
        geom::quad(&mut out, entry, corner, exit);
    }
    out
}

/// Steps `distance` from `from` towards `to`, stopping halfway if the edge is
/// shorter than twice the radius so neighbouring corners cannot overlap.
fn towards(from: Pt, to: Pt, distance: f32) -> Pt {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let length = (dx * dx + dy * dy).sqrt().max(f32::EPSILON);
    let step = distance.min(length * 0.5) / length;
    Pt::new(from.x + dx * step, from.y + dy * step)
}

/// The four corners of one keycap, inset by `shrink` towards its centre. The
/// reference rounds each cap by 1.6px; at this scale that radius is most of what
/// separates a mechanical keyboard from a grid of tiles.
fn key_quad(corners: [Pt; 4], shrink: f32) -> Poly {
    let center = Pt::new(
        (corners[0].x + corners[1].x + corners[2].x + corners[3].x) / 4.0,
        (corners[0].y + corners[1].y + corners[2].y + corners[3].y) / 4.0,
    );
    let inset = corners
        .iter()
        .map(|corner| {
            Pt::new(
                corner.x + (center.x - corner.x) * shrink,
                corner.y + (center.y - corner.y) * shrink,
            )
        })
        .collect::<Vec<_>>();
    let radius = (1.6 * (1.0 - shrink)).max(0.6);
    rounded_quad([inset[0], inset[1], inset[2], inset[3]], radius)
}

/// The reference's own case rim: `su` grows by about 1.4% a side, `sv` by 4% a
/// side. The vertical growth is the visible one — it is the border above and
/// below the caps that stops them floating off the board.
const DECK_INSET_U: f32 = 0.014;
const DECK_INSET_V: f32 = 0.04;

/// How far past the end of the tail the light is painted at all. Beyond this it
/// is under one part in 255 of the deck, which is below what the panel shows.
const MARQUEE_INVISIBLE: f32 = 0.68;

/// The peak of the under-key bloom, in the same 0..255 alpha the wash uses.
const MARQUEE_BLOOM: f32 = 135.0;

/// Where the board's sweep of light is, and what it is made of.
///
/// The reference recomputes this per call from `marqueePhase`; keeping the head,
/// the hue and the axis in one place is what lets the deck's wash and the caps
/// that sit on it agree about where the light is, which is the whole effect.
struct Marquee {
    /// 0 at the deck's far corner, 1 at its near one.
    head: f32,
    /// Where the head sits on the colour wheel, in turns.
    hue: f32,
    /// The deck's far corner, and the vector from it to the near one: the axis
    /// the sweep runs down.
    origin: Pt,
    axis: Pt,
    length2: f32,
}

impl Marquee {
    fn new(phase: f32) -> Self {
        let origin = deck_point(-DECK_INSET_U, -DECK_INSET_V);
        let far = deck_point(1.0 + DECK_INSET_U, 1.0 + DECK_INSET_V);
        let axis = Pt::new(far.x - origin.x, far.y - origin.y);
        Self {
            head: phase.rem_euclid(1.0),
            // One hue cycle per sweep, so the board reads as backlight rather
            // than as paint. The half-wheel offset is the reference's: a sweep
            // then starts somewhere other than red.
            hue: (phase + 0.52).rem_euclid(1.0),
            origin,
            axis,
            length2: axis.x * axis.x + axis.y * axis.y,
        }
    }

    /// Where a point on the board sits along the axis, clamped to the ends: what
    /// a cap asks for.
    fn along(&self, point: Pt) -> f32 {
        self.raw_along(point).clamp(0.0, 1.0)
    }

    /// The same without the clamp, for the crossings that build the bands: a
    /// corner of the deck projects slightly past an end, and clamping it would
    /// move the crossing off the edge it belongs to.
    fn raw_along(&self, point: Pt) -> f32 {
        let across =
            (point.x - self.origin.x) * self.axis.x + (point.y - self.origin.y) * self.axis.y;
        across / self.length2
    }

    /// How far down the tail a point at `along` sits: zero at the head and
    /// growing behind it. It wraps at the corner, because the sweep is periodic
    /// and its tail is still crossing the deck when its head comes round again.
    fn behind(&self, along: f32) -> f32 {
        (self.head - along).rem_euclid(1.0)
    }

    /// The wave's own falloff at `along`, 0 to 1.
    fn strength(&self, along: f32) -> f32 {
        (-self.behind(along) / crate::palette::MARQUEE_FALLOFF).exp()
    }

    /// The distance down the tail that leaves `alpha` of the head's light.
    fn tail_for(&self, alpha: f32) -> f32 {
        let share = (alpha / crate::palette::MARQUEE_PEAK).clamp(1.0e-4, 1.0);
        -crate::palette::MARQUEE_FALLOFF * share.ln()
    }

    /// Where the head itself is, in canvas pixels.
    fn head_point(&self) -> Pt {
        Pt::new(
            self.origin.x + self.axis.x * self.head,
            self.origin.y + self.axis.y * self.head,
        )
    }
}

/// The backlight under the caps: a comet of light sweeping diagonally across the
/// board, a bright head and a long tail.
///
/// The reference fills the whole deck with one 24-stop `LinearGradientBrush` and
/// adds a radial lamp at the head. Neither survives the frame contract, which
/// carries one uv per vertex and paints flat swatches, so the same gradient is
/// cut into straight-sided bands along the diagonal and every vertex of a band
/// asks the palette for the light at its own position. The palette's table is
/// what turns those positions back into the reference's continuous hue and
/// exponential tail.
fn push_marquee(parts: &mut Vec<Part>, palette: &Palette, marquee: &Marquee) {
    /// Bands along the diagonal. Each is straight-sided, so this is what turns
    /// the tail's curve into a curve: at thirty-two the chord of a band is
    /// within a percent of the exponential across it.
    const SEGMENTS: usize = 32;

    let deck = deck_quad(DECK_INSET_U, DECK_INSET_V, 0.0);
    // Even cuts for the curve, plus the head itself: the light's leading edge is
    // a step, and a band that straddled it would smear it over a whole segment.
    let mut cuts: Vec<f32> = (0..=SEGMENTS)
        .map(|index| index as f32 / SEGMENTS as f32)
        .chain(std::iter::once(marquee.head))
        .collect();
    cuts.sort_by(f32::total_cmp);

    // Each cut is measured where it crosses the board's edge rather than by
    // clipping a wide quad: the bands then share their edges exactly, so the
    // light has no seams, and nothing can poke out over the case.
    let mut spans: Vec<(Pt, Pt)> = cuts
        .iter()
        .filter_map(|cut| deck_span(&deck, marquee, *cut))
        .collect();
    spans.dedup_by(|a, b| (a.0.x - b.0.x).abs() < 0.01 && (a.0.y - b.0.y).abs() < 0.01);

    for pair in spans.windows(2) {
        let (near, far) = (pair[0], pair[1]);
        let (start, end) = (near.0, near.1);
        // The two ends of a band are all a straight-sided shape can carry: if
        // both are past the end of the tail, nothing between them is lit either.
        let behind = |point: Pt| marquee.behind(marquee.along(point));
        if behind(start) > MARQUEE_INVISIBLE && behind(end) > MARQUEE_INVISIBLE {
            continue;
        }
        let band = [start, near.1, far.1, far.0];
        let uv: [[f32; 2]; 4] = band.map(|point| palette.wash_uv(marquee.hue, behind(point)));
        if let Some(part) = Part::quad(Tone::DeckTop, band, uv) {
            parts.push(part);
        }
    }

    push_marquee_lamp(parts, marquee, &deck);
}

/// Where a cut across the board leaves it: the two points of the edge it crosses,
/// ordered by which side of the diagonal they are on.
///
/// A convex board is crossed exactly twice, so the pair furthest apart is the
/// span; the ordering is what keeps neighbouring bands from twisting into a
/// bowtie where the diagonal passes a corner. A cut through a corner itself
/// crosses both its edges at one point, and comes back as a span of nothing -
/// which is the corner wedge a band is still meant to cover, so the painter
/// keeps it rather than dropping the band. Every cut inside the board's reach
/// crosses it, so the caller only ever loses a band to a deck it cannot cross
/// at all.
fn deck_span(deck: &[Pt], marquee: &Marquee, cut: f32) -> Option<(Pt, Pt)> {
    // The board's corners are rounded, so its outline stops a hair short of
    // both ends of the diagonal: the cut at 0 and the cut at 1 are meant to be
    // the two corner wedges, and without this they fall outside a board they
    // are supposed to cross. Pulling them back onto the outline makes them the
    // wedges they were meant to be.
    let mut reach = (f32::INFINITY, f32::NEG_INFINITY);
    for point in deck {
        let along = marquee.raw_along(*point);
        reach = (reach.0.min(along), reach.1.max(along));
    }
    let cut = cut.clamp(reach.0, reach.1);

    let mut hits: Vec<Pt> = Vec::new();
    for index in 0..deck.len() {
        let a = deck[index];
        let b = deck[(index + 1) % deck.len()];
        let (from, to) = (marquee.raw_along(a), marquee.raw_along(b));
        let (low, high) = (from.min(to), from.max(to));
        if cut < low - 1.0e-6 || cut > high + 1.0e-6 {
            continue;
        }
        let run = to - from;
        let along = if run.abs() < 1.0e-9 {
            0.0
        } else {
            (cut - from) / run
        };
        let hit = Pt::new(a.x + (b.x - a.x) * along, a.y + (b.y - a.y) * along);
        // A cut through a corner lands on two edges at once; one point is enough.
        if hits
            .iter()
            .all(|other| (other.x - hit.x).abs() + (other.y - hit.y).abs() > 0.01)
        {
            hits.push(hit);
        }
    }
    let (mut first, mut second) = (*hits.first()?, *hits.get(1).unwrap_or(&hits[0]));
    let gap = |a: Pt, b: Pt| (a.x - b.x).powi(2) + (a.y - b.y).powi(2);
    for point in hits.iter().skip(2).copied() {
        if gap(point, second) > gap(first, second) {
            first = point;
        } else if gap(point, first) > gap(first, second) {
            second = point;
        }
    }
    let normal = Pt::new(-marquee.axis.y, marquee.axis.x);
    let side = |point: Pt| {
        (point.x - marquee.origin.x) * normal.x + (point.y - marquee.origin.y) * normal.y
    };
    if side(first) <= side(second) {
        Some((first, second))
    } else {
        Some((second, first))
    }
}

/// The white-hot lamp at the head of the comet.
///
/// A light on the board rather than a light in the room, so it is clipped to the
/// deck exactly like the wash under it. The reference's radial gradient becomes
/// five nested discs: a swatch can only step, and nested steps read as a glow.
fn push_marquee_lamp(parts: &mut Vec<Part>, marquee: &Marquee, deck: &[Pt]) {
    /// The reference's own lamp radius.
    const REACH: f32 = 44.0;

    let center = marquee.head_point();
    for ring in (0..5).rev() {
        let scale = 0.35 + ring as f32 * 0.16;
        let lamp = geom::ellipse(center, REACH * scale, REACH * scale);
        for loop_ in geom::clip(&lamp, deck) {
            if let Some(mut part) = Part::solid(Tone::Sparkle, loop_) {
                part.opacity = 0.12;
                parts.push(part);
            }
        }
    }
}

fn push_keyboard(parts: &mut Vec<Part>, palette: &Palette, press: &Press, view: &CatView) {
    const CASE_DEPTH: f32 = 4.5;

    if let Some(part) = Part::solid(
        Tone::Shadow,
        deck_quad(DECK_INSET_U, DECK_INSET_V, CASE_DEPTH + 2.0),
    ) {
        parts.push(part);
    }
    if let Some(part) = Part::solid(
        Tone::DeckBase,
        deck_quad(DECK_INSET_U, DECK_INSET_V, CASE_DEPTH),
    ) {
        parts.push(part);
    }
    if let Some(part) = Part::solid(Tone::DeckTop, deck_quad(DECK_INSET_U, DECK_INSET_V, 0.0)) {
        parts.push(part);
    }

    // The backlight sits on the deck and under the caps, in that order, so a
    // sweep passes behind the keys rather than over them.
    let marquee = Marquee::new(view.marquee_phase);
    push_marquee(parts, palette, &marquee);

    const PAD_U: f32 = 0.0028;
    const PAD_V: f32 = 0.014;

    for cap in keycaps() {
        // Laid out facing the cat: the board is turned 180 degrees, so the
        // spacebar row lands nearest the viewer and Esc on the far corner.
        let u0 = 1.0 - (cap.x_units + cap.width_units) / KEYBOARD_UNITS + PAD_U;
        let u1 = 1.0 - cap.x_units / KEYBOARD_UNITS - PAD_U;
        let v0 = 1.0 - (cap.row as f32 + 1.0) / ROW_COUNT as f32 + PAD_V;
        let v1 = 1.0 - cap.row as f32 / ROW_COUNT as f32 - PAD_V;

        // A pressed cap sinks towards the deck before it lights up. Two pixels of
        // travel is all the perspective has room for, but it is what separates a
        // key that was hit from one that merely changed colour.
        let glow = press.glow(cap.key);
        let sink = glow * 1.9;
        let corners = [
            deck_point(u0, v0),
            deck_point(u1, v0),
            deck_point(u1, v1),
            deck_point(u0, v1),
        ]
        .map(|corner| corner.offset(0.0, sink));

        // How far the sweep has carried this cap towards its lit colour. The
        // reference reads it off the cap's centre along the same diagonal the
        // wash runs down.
        let carried = marquee.strength(marquee.along(center_of(corners)));
        // A cap that was actually hit keeps the press colour: that key is what
        // the eye is on, and it is only lit for a fifth of a second anyway.
        let struck = glow > 0.06;
        let lit_by_sweep = !struck && carried > 0.015;

        // A thin border reads as the key gap at this scale; drawing it as an
        // expanded quad underneath costs one drawable more than the fill and
        // no extra geometry language.
        let border = match lit_by_sweep && carried > 0.10 {
            // A cap the head of the comet has reached is outlined in the
            // sweep's own colour, which is what keeps its leading edge sharp.
            true => Part::sampled(
                Tone::KeyBorder,
                rounded_quad(corners, 1.6),
                palette.wash_uv(marquee.hue, 0.0),
            ),
            false => Part::solid(Tone::KeyBorder, rounded_quad(corners, 1.6)),
        };
        if let Some(part) = border {
            parts.push(part);
        }
        // The cap itself is inset just enough to leave the border visible. The
        // reference strokes a 0.65pt line over the full cap; at this scale that
        // is a little over half a pixel a side, which works out to this fraction
        // of a cap's width. Insets that are any wider eat into the white and the
        // keys read as small and tightly packed instead of wide and airy.
        let fill = match lit_by_sweep {
            true => Part::sampled(
                Tone::KeyFill,
                key_quad(corners, 0.055),
                palette.cap_uv(marquee.hue, carried, cap.amber),
            ),
            false => Part::solid(keycap_tone(cap.amber, glow), key_quad(corners, 0.055)),
        };
        if let Some(part) = fill {
            parts.push(part);
        }

        // Where the beam is hottest the light spills between the caps instead of
        // stopping at their edges. The reference paints one radial gradient per
        // such cap; here it is three discs, because a swatch can only step.
        if lit_by_sweep && carried > 0.45 {
            let bloom = (carried - 0.45) / 0.55;
            for (scale, share) in [(1.0, 0.30), (0.72, 0.26), (0.46, 0.22)] {
                let reach = 15.0 * scale;
                let uv =
                    palette.wash_uv(marquee.hue, marquee.tail_for(MARQUEE_BLOOM * bloom * share));
                let glow_disc = geom::ellipse(center_of(corners), reach, reach * 0.7);
                if let Some(part) = Part::sampled(Tone::KeyFill, glow_disc, uv) {
                    parts.push(part);
                }
            }
        }

        // The spacebar sits under the cat, whose legs hide its middle, so the
        // reference labels the end that stays visible instead of the centre.
        let across = match cap.key {
            PhysicalKey::Space => 0.82,
            _ => 0.5,
        };
        push_legends(parts, corners, legend_for(cap.key), across);
    }

    push_press_halos(parts, press);
}

/// The centre of a keycap, for the two things the sweep needs to know about it.
fn center_of(corners: [Pt; 4]) -> Pt {
    Pt::new(
        (corners[0].x + corners[1].x + corners[2].x + corners[3].x) / 4.0,
        (corners[0].y + corners[1].y + corners[2].y + corners[3].y) / 4.0,
    )
}

/// The soft backlight a held key throws onto the board around it. The reference
/// draws one radial gradient per key; the swatch row can only be flat, so the
/// falloff is three concentric discs that fade outwards, added as the press
/// deepens so a light tap does not light up the whole board.
fn push_press_halos(parts: &mut Vec<Part>, press: &Press) {
    for (key, glow) in press.lit() {
        if glow <= 0.05 {
            continue;
        }
        let Some(center) = crate::keymap::canvas_point(key) else {
            continue;
        };
        let radius = 17.0 + glow * 6.0;
        // Six discs rather than three: a flat swatch can only step, so the more
        // steps there are the less the edge reads as a cut-out circle.
        let scaling: &[(Tone, f32)] = &[
            (Tone::GlowHaloFar, 1.0),
            (Tone::GlowHaloFar, 0.85),
            (Tone::GlowHaloMid, 0.70),
            (Tone::GlowHaloMid, 0.55),
            (Tone::GlowHaloNear, 0.40),
            (Tone::GlowHaloNear, 0.24),
        ];
        for &(tone, scale) in scaling {
            let reach = radius * scale;
            if let Some(part) = Part::solid(tone, geom::ellipse(center, reach, reach)) {
                parts.push(part);
            }
        }
    }
}

/// Which swatch a keycap is filled with, from how hard it is being pressed.
///
/// The reference blends the cap towards the eye colour continuously; the render
/// contract carries one u coordinate per vertex, so the three stops it would
/// have passed through are baked into the palette row and picked here.
fn keycap_tone(amber: bool, glow: f32) -> Tone {
    match glow {
        glow if glow > 0.72 => Tone::KeyGlowStrong,
        glow if glow > 0.42 => Tone::KeyGlowMid,
        glow if glow > 0.06 => Tone::KeyGlowSoft,
        _ if amber => Tone::Accent,
        _ => Tone::KeyFill,
    }
}

/// What the reference prints on each cap, spelled as the reference spells it.
///
/// `keycapLegend` in `CatRenderer.hpp` is the table: `ESC`, `Ctrl`, `Alt`,
/// `Win`, and a shape for each of tab, caps lock, shift, backspace and return.
/// The modifiers print their names rather than the marks macOS puts on them -
/// `⌃` and `⌥` are two-stroke signatures that a capital's worth of
/// panel pixels cannot resolve, and the reference has already made that call.
///
/// The space bar is lowercase `space`, which needs the eleven lowercase cells
/// the atlas carries for exactly these four words.
fn legend_for(key: PhysicalKey) -> &'static str {
    use PhysicalKey::*;
    match key {
        Escape => "ESC",
        K0 => "0",
        K1 => "1",
        K2 => "2",
        K3 => "3",
        K4 => "4",
        K5 => "5",
        K6 => "6",
        K7 => "7",
        K8 => "8",
        K9 => "9",
        Minus => "-",
        Equal => "=",
        Backspace => "\u{232b}",
        Tab => "\u{21e5}",
        Q => "Q",
        W => "W",
        E => "E",
        R => "R",
        T => "T",
        Y => "Y",
        U => "U",
        I => "I",
        O => "O",
        P => "P",
        LeftBracket => "[",
        RightBracket => "]",
        Backslash => "\\",
        CapsLock => "\u{21ea}",
        A => "A",
        S => "S",
        D => "D",
        F => "F",
        G => "G",
        H => "H",
        J => "J",
        K => "K",
        L => "L",
        Semicolon => ";",
        Quote => "'",
        Enter => "\u{21b5}",
        LeftShift | RightShift => "\u{21e7}",
        Z => "Z",
        X => "X",
        C => "C",
        V => "V",
        B => "B",
        N => "N",
        M => "M",
        Comma => ",",
        Period => ".",
        Slash => "/",
        ArrowUp => "\u{2191}",
        LeftControl => "Ctrl",
        LeftOption | RightOption => "Alt",
        LeftCommand | RightCommand => "Win",
        Space => "space",
        ArrowLeft => "\u{2190}",
        ArrowDown => "\u{2193}",
        ArrowRight => "\u{2192}",
    }
}

/// A point on the cap, given in `s` across and `t` down, both 0..1.
///
/// The corners arrive as `(u0,v0) (u1,v0) (u1,v1) (u0,v1)`. `v0` is the far
/// edge, which sits higher on the canvas, and `v1` the near one under the cat,
/// so `t` — measured downwards, as text is — walks from the `v0` edge to the
/// `v1` one.
fn point_on_cap(corners: [Pt; 4], s: f32, t: f32) -> Pt {
    let mix = |a: Pt, b: Pt, k: f32| Pt::new(a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k);
    // `t` walks from the far edge down to the near one, which is the direction
    // text reads in. A legend that has to face the cat is turned in
    // `push_legends`, not here, so this stays the mapping the geometry means.
    let top = mix(corners[0], corners[1], s);
    let bottom = mix(corners[3], corners[2], s);
    mix(top, bottom, t)
}

/// The em the reference sets a legend at: 5.2 for one character, 3.9 for a word.
fn legend_point(characters: usize) -> f32 {
    if characters <= 1 {
        LEGEND_POINT
    } else {
        LEGEND_POINT_WORD
    }
}

/// How far the pen moves after `character`, in canvas pixels.
///
/// A cell is sixteen texels and a capital fills ten of them, so a texel is
/// `cap / 10` canvas pixels wide and an advance reads straight off the atlas.
fn legend_advance(character: char, point: f32) -> f32 {
    let per_texel = point * SEGOE_CAP_RATIO / crate::legend_glyphs::INK_ROWS as f32;
    crate::legend_glyphs::advance(character).unwrap_or(crate::legend_glyphs::CELL) as f32
        * per_texel
}

/// How wide a legend sets, in canvas pixels, with no tracking and no squeeze -
/// the reference lets the face's own advances decide and never shrinks a word.
fn legend_width(legend: &str) -> f32 {
    let point = legend_point(legend.chars().count());
    legend
        .chars()
        .map(|character| legend_advance(character, point))
        .sum()
}

/// Draws one legend across a cap, one quad per character.
///
/// There is no glyph stage in the frame contract, so the atlas is read the same
/// way everything else is: a quad whose corners name a cell of the texture. The
/// perspective comes from the cap it sits on, which is why the characters are
/// placed by interpolating the cap's own corners instead of being transformed
/// afterwards.
///
/// The style is the reference's, not a size that suits the panel: a capital is
/// 3.7 canvas pixels tall, which the panel shows as about eight device pixels.
/// That is small, and it is what the reference asks for - the cells carry eight
/// bits of coverage so eight pixels still resolve a stroke, but the size itself
/// is not ours to inflate.
fn push_legends(parts: &mut Vec<Part>, corners: [Pt; 4], legend: &str, across: f32) {
    if legend.is_empty() {
        return;
    }
    let characters: Vec<char> = legend.chars().collect();
    let point = legend_point(characters.len());
    let cap = point * SEGOE_CAP_RATIO;
    // A cell is sixteen texels square but only ten of them carry a capital, so
    // the square has to be the cell's height and the ink lands at the cap.
    let side = cap * crate::legend_glyphs::CELL as f32 / crate::legend_glyphs::INK_ROWS as f32;
    let width = legend_width(legend);

    let cap_width = ((corners[1].x - corners[0].x).powi(2) + (corners[1].y - corners[0].y).powi(2))
        .sqrt()
        .max(1.0);
    let cap_height = ((corners[3].y - corners[0].y).powi(2)
        + (corners[3].x - corners[0].x).powi(2))
    .sqrt()
    .max(1.0);

    // Everything is placed in cap units and then reflected about the label's
    // own centre when the deck prints the way the reference prints it. A
    // reflection in both axes is the 180 degree turn, and doing it here rather
    // than to the finished corners keeps every quad on the deck's plane - a
    // screen-space rotation would lift a glyph off the cap it belongs to.
    let place = |s: f32, t: f32| {
        if LEGENDS_FACE_THE_CAT {
            point_on_cap(corners, 2.0 * across - s, 1.0 - t)
        } else {
            point_on_cap(corners, s, t)
        }
    };

    let half_height = (side / cap_height).min(0.9) * 0.5;
    let half_width = side / cap_width * 0.5;
    let (top, bottom) = (0.5 - half_height, 0.5 + half_height);
    let mut pen = across - width / cap_width * 0.5;

    for character in characters {
        let step = legend_advance(character, point) / cap_width;
        // The cell is centred on the advance, not hung from its left edge: a
        // cell carries the side bearings that the advance already counts.
        let centre = pen + step * 0.5;
        pen += step;
        let Some(cell) = Palette::legend_cell(character) else {
            continue;
        };
        let (left, right) = (centre - half_width, centre + half_width);
        let quad = [
            place(left, top),
            place(right, top),
            place(right, bottom),
            place(left, bottom),
        ];
        let uv = [
            [cell[0], cell[1]],
            [cell[0] + cell[2], cell[1]],
            [cell[0] + cell[2], cell[1] + cell[3]],
            [cell[0], cell[1] + cell[3]],
        ];
        // The tone is only a fallback: `uv` wins in the drawable builder, so the
        // colour here is what the character would take if the atlas were missing.
        if let Some(part) = Part::textured(Tone::Crease, quad, uv) {
            parts.push(part);
        }
    }
}

/// A rectangle centred on `center`, turned by `rotation`, shifted down by `dy`.
fn quad_centered(center: Pt, width: f32, height: f32, rotation: f32, dy: f32) -> [Pt; 4] {
    let (sin, cos) = rotation.sin_cos();
    let (hw, hh) = (width * 0.5, height * 0.5);
    [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(x, y)| {
        Pt::new(
            center.x + x * cos - y * sin,
            center.y + dy + x * sin + y * cos,
        )
    })
}

fn rotate_about(point: Pt, center: Pt, rotation: f32) -> Pt {
    let (sin, cos) = rotation.sin_cos();
    let (dx, dy) = (point.x - center.x, point.y - center.y);
    Pt::new(
        center.x + dx * cos - dy * sin,
        center.y + dx * sin + dy * cos,
    )
}

/// The keycaps rising off the board on a press.
///
/// The reference stacks three rectangles: a dark base peeking out below for
/// thickness, the warm white face, and the legend on the face. The pop-in is
/// what sells it — the cap is nearly full size immediately and overshoots
/// slightly, so it reads as something that was hit rather than faded in.
fn push_badges(parts: &mut Vec<Part>, badges: &[Badge]) {
    for badge in badges {
        let scale = if badge.age < 0.09 {
            let t = badge.age / 0.09;
            0.72 + 0.38 * (t * std::f32::consts::PI * 0.65).sin()
        } else if badge.age < 0.18 {
            1.10 - 0.10 * ((badge.age - 0.09) / 0.09)
        } else {
            1.0
        };
        let opacity = badge.opacity();
        if opacity <= 0.004 {
            continue;
        }

        let legend = legend_for(badge.key);
        let characters = legend.chars().count().max(1);
        // 11.5pt bold for one character, 10pt for a word, as cap heights: the
        // font's cap ratio is 0.716.
        let cap = if characters <= 1 { 8.2 } else { 7.2 };
        let legend_w = badge_legend_width(cap, legend);
        let face_w = (legend_w + 12.0).max(23.0) * scale;
        let face_h = 22.0 * scale;
        let center = badge.position;

        let base = quad_centered(center, face_w + 3.0, face_h + 3.0, badge.rotation, 2.5);
        if let Some(mut part) = Part::solid(Tone::Shadow, rounded_quad(base, 5.5)) {
            part.opacity = opacity * 0.95;
            parts.push(part);
        }
        let face = quad_centered(center, face_w, face_h, badge.rotation, 0.0);
        if let Some(mut part) = Part::solid(Tone::BadgeFace, rounded_quad(face, 5.2)) {
            part.opacity = opacity;
            parts.push(part);
        }

        push_badge_legend(parts, center, cap * scale, legend, badge.rotation, opacity);
    }
}

/// The square a badge cell is drawn into, in canvas pixels, at cap height
/// `cap`.
///
/// A badge cell is square and twenty-four texels on a side, but only twenty of
/// those rows carry the capital. Mapping the whole cell onto the cap height
/// would draw the label at five sixths of its size, so the square is the cell's
/// full height and the ink lands at the cap.
fn badge_side(cap: f32) -> f32 {
    cap * crate::badge_glyphs::CELL as f32 / crate::badge_glyphs::INK_ROWS as f32
}

/// How wide a badge label runs at cap height `cap`, in canvas pixels.
///
/// Each character moves the pen by its own advance rather than by the cell's
/// width, which is what keeps a word from being set as a row of squares.
fn badge_legend_width(cap: f32, legend: &str) -> f32 {
    let per_texel = badge_side(cap) / crate::badge_glyphs::CELL as f32;
    legend
        .chars()
        .map(|character| {
            let texels =
                crate::badge_glyphs::advance(character).unwrap_or(crate::badge_glyphs::CELL);
            texels as f32 * per_texel
        })
        .sum()
}

/// The label on a badge, centred on its face.
fn push_badge_legend(
    parts: &mut Vec<Part>,
    center: Pt,
    cap: f32,
    legend: &str,
    rotation: f32,
    opacity: f32,
) {
    let characters: Vec<char> = legend.chars().collect();
    if characters.is_empty() {
        return;
    }
    let side = badge_side(cap);
    let per_texel = side / crate::badge_glyphs::CELL as f32;
    let top = center.y - side * 0.5;
    let mut pen = center.x - badge_legend_width(cap, legend) * 0.5;

    for character in characters {
        let advance = crate::badge_glyphs::advance(character).unwrap_or(crate::badge_glyphs::CELL)
            as f32
            * per_texel;
        let Some(cell) = Palette::badge_cell(character) else {
            pen += advance;
            continue;
        };
        // The cell is centred on the advance, not hung from its left edge: a
        // cell carries side bearings that the advance does not.
        let left = pen + (advance - side) * 0.5;
        let quad = [
            Pt::new(left, top),
            Pt::new(left + side, top),
            Pt::new(left + side, top + side),
            Pt::new(left, top + side),
        ]
        .map(|point| rotate_about(point, center, rotation));
        let uv = [
            [cell[0], cell[1]],
            [cell[0] + cell[2], cell[1]],
            [cell[0] + cell[2], cell[1] + cell[3]],
            [cell[0], cell[1] + cell[3]],
        ];
        if let Some(mut part) = Part::textured(Tone::Crease, quad, uv) {
            part.opacity = opacity;
            parts.push(part);
        }
        pen += advance;
    }
}

/// The "z"s drifting off a sleeping cat.
///
/// The reference draws a lowercase z with the system font at 11pt, growing to
/// 14pt as it rises, in the eye colour. Three strokes is a polyline, so this
/// needs no atlas cell of its own.
fn push_sparkles(parts: &mut Vec<Part>, sparkles: &[Sparkle]) {
    for sparkle in sparkles {
        let progress = sparkle.progress();
        // Sine on the 0..1 life: swells in and out instead of popping.
        let opacity = (progress * std::f32::consts::PI).sin() * 0.85;
        if opacity <= 0.004 {
            continue;
        }
        let cap = (11.0 + progress * 3.0) * 0.716;
        let width = cap * 0.62;
        let (x, y) = (sparkle.position.x, sparkle.position.y);
        let spine = [
            Pt::new(x, y),
            Pt::new(x + width, y),
            Pt::new(x, y + cap),
            Pt::new(x + width, y + cap),
        ];
        if let Some(mut part) = Part::solid(Tone::Iris, geom::stroke(&spine, 1.8)) {
            part.opacity = opacity;
            parts.push(part);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The legends the reference draws as shapes rather than as words. The
    /// modifier marks `⌃ ⌥ ⌘` are not here: the reference prints those keys as
    /// `Ctrl`, `Alt` and `Win`, and those are words the atlas already spells.
    const SYMBOLS: &[char] = &[
        '\u{21e5}', '\u{21ea}', '\u{21e7}', '\u{232b}', '\u{21b5}', '\u{2191}', '\u{2193}',
        '\u{2190}', '\u{2192}',
    ];

    /// The mark tones, in one place: a part is a coat mark if the palette
    /// painted it with one of them.
    const MARK_TONES: &[Tone] = &[
        Tone::CoatStripeSoft,
        Tone::CoatStripeStrong,
        Tone::CoatPatch,
        Tone::CoatCap,
        Tone::CoatBrow,
    ];

    fn painted(coat: crate::palette::CoatTheme) -> Vec<Part> {
        let palette = Palette::new(crate::palette::Appearance {
            coat,
            keyboard: crate::palette::KeyboardTheme::ClassicMilk,
            eyes: crate::palette::EyeTheme::NeonChartreuse,
        });
        let mut motion = crate::physics::Motion::new();
        let view = motion.update(0.0);
        crate::painter_parts_live(
            &palette,
            &view,
            motion.press(),
            motion.badges(),
            motion.sparkles(),
        )
    }

    fn painted_pose(coat: crate::palette::CoatTheme, view: &CatView) -> Vec<Part> {
        let palette = Palette::new(crate::palette::Appearance {
            coat,
            keyboard: crate::palette::KeyboardTheme::ClassicMilk,
            eyes: crate::palette::EyeTheme::NeonChartreuse,
        });
        let press = Press::default();
        crate::painter_parts_live(&palette, view, &press, &[], &[])
    }

    fn bounding_box(part: &Part) -> (f32, f32, f32, f32) {
        let xs: Vec<f32> = part.outline.iter().map(|point| point.x).collect();
        let ys: Vec<f32> = part.outline.iter().map(|point| point.y).collect();
        (
            xs.iter().cloned().fold(f32::MAX, f32::min),
            ys.iter().cloned().fold(f32::MAX, f32::min),
            xs.iter().cloned().fold(f32::MIN, f32::max),
            ys.iter().cloned().fold(f32::MIN, f32::max),
        )
    }

    /// A rested cat has no mouth to draw; a yawning one grows a wide one below
    /// the eyes, and a wider one the further the jaw is open.
    #[test]
    fn a_yawn_opens_a_mouth_and_grows_it_with_the_jaw() {
        let resting = painted_pose(crate::palette::CoatTheme::ClassicBlack, &CatView::rest());
        assert!(
            !resting.iter().any(|part| part.tone == Tone::YawnInner),
            "the cat has a mouth at rest"
        );

        let widest = |yawn: f32| {
            let view = CatView {
                yawn,
                eye_open: 1.0 - yawn * 0.96,
                ..CatView::rest()
            };
            let parts = painted_pose(crate::palette::CoatTheme::ClassicBlack, &view);
            let mouth = parts
                .iter()
                .find(|part| part.tone == Tone::YawnInner)
                .expect("no mouth on a yawning cat");
            let (left, top, right, bottom) = bounding_box(mouth);
            let head = Head::new(&view);
            (
                right - left,
                bottom - top,
                (top + bottom) * 0.5 - head.center.y,
            )
        };

        let (half, _, _) = widest(0.5);
        let (full, full_height, centre) = widest(1.0);
        assert!(full > 12.0, "the full yawn is only {full} wide");
        assert!(full > half, "the mouth does not open: {half} -> {full}");
        assert!(full_height > 12.0, "the mouth is {full_height} tall");
        // Below the middle of the head, which is where the reference puts it.
        assert!(
            (5.0..40.0).contains(&centre),
            "the mouth sits {centre} below the head's centre"
        );
    }

    /// The mouth is inside the head, not floating beside it: its widest point
    /// must still be within half the head's own width of the centre line.
    #[test]
    fn the_mouth_stays_on_the_face() {
        let view = CatView {
            yaw: 0.5,
            pitch: -0.3,
            tilt: 0.2,
            yawn: 1.0,
            ..CatView::rest()
        };
        let head = Head::new(&view);
        let parts = painted_pose(crate::palette::CoatTheme::ClassicBlack, &view);
        for part in parts.iter().filter(|part| {
            matches!(
                part.tone,
                Tone::YawnInner | Tone::Tongue | Tone::Fang | Tone::YawnShadow | Tone::YawnDeep
            )
        }) {
            for point in &part.outline {
                let reach = (point.x - head.center.x).hypot(point.y - head.center.y);
                assert!(
                    reach < 45.0,
                    "{:?} reaches {reach} from the head",
                    part.tone
                );
            }
        }
    }

    /// Only the Siamese sets `nose` and `mouth` in the reference, so only the
    /// Siamese is drawn with them.
    #[test]
    fn only_the_siamese_has_a_nose() {
        for (coat, want) in [
            (crate::palette::CoatTheme::ClassicBlack, false),
            (crate::palette::CoatTheme::Siamese, true),
            (crate::palette::CoatTheme::Shorthair, false),
            (crate::palette::CoatTheme::OrangeWhite, false),
        ] {
            let parts = painted(coat);
            let noses = parts.iter().filter(|part| part.tone == Tone::Nose).count();
            let mouths = parts
                .iter()
                .filter(|part| part.tone == Tone::MouthLine)
                .count();
            assert_eq!(noses == 1, want, "{coat:?} painted {noses} noses");
            assert_eq!(mouths == 1, want, "{coat:?} painted {mouths} mouth lines");
        }
    }

    /// The nose stays; the mouth line gives way, so the yawn is not cut across
    /// by a closed mouth.
    #[test]
    fn the_siamese_mouth_line_gives_way_to_the_yawn() {
        let view = CatView {
            yawn: 1.0,
            ..CatView::rest()
        };
        let parts = painted_pose(crate::palette::CoatTheme::Siamese, &view);
        assert!(
            !parts.iter().any(|part| part.tone == Tone::MouthLine),
            "the closed mouth is still drawn over an open one"
        );
        assert!(
            parts.iter().any(|part| part.tone == Tone::YawnInner),
            "no open mouth"
        );
        assert_eq!(
            parts.iter().filter(|part| part.tone == Tone::Nose).count(),
            1,
            "the nose went with the mouth line"
        );
    }

    fn part_area(part: &Part) -> f32 {
        part.indices
            .iter()
            .map(|[a, b, c]| {
                let (a, b, c) = (
                    part.outline[*a as usize],
                    part.outline[*b as usize],
                    part.outline[*c as usize],
                );
                ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() * 0.5
            })
            .sum()
    }

    fn distance_to_outline(point: Pt, polygon: &[Pt]) -> f32 {
        let mut best = f32::MAX;
        for index in 0..polygon.len() {
            let a = polygon[index];
            let b = polygon[(index + 1) % polygon.len()];
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let length = dx * dx + dy * dy;
            let t = if length <= f32::EPSILON {
                0.0
            } else {
                (((point.x - a.x) * dx + (point.y - a.y) * dy) / length).clamp(0.0, 1.0)
            };
            let nearest = Pt::new(a.x + dx * t, a.y + dy * t);
            best = best.min((point.x - nearest.x).hypot(point.y - nearest.y));
        }
        best
    }

    /// The two plain coats carry no markings at all and the two tabbies do.
    /// A coat switch that left a stripe behind would be worse than no stripes.
    #[test]
    fn only_the_patterned_coats_wear_marks() {
        for (coat, want) in [
            (crate::palette::CoatTheme::ClassicBlack, false),
            (crate::palette::CoatTheme::Siamese, false),
            (crate::palette::CoatTheme::Shorthair, true),
            (crate::palette::CoatTheme::OrangeWhite, true),
        ] {
            let marks = painted(coat)
                .iter()
                .filter(|part| MARK_TONES.contains(&part.tone))
                .count();
            assert_eq!(marks > 0, want, "{coat:?} painted {marks} mark parts");
        }
    }

    /// The reference clips every mark with the silhouette; this is the check
    /// that the same happened here.
    ///
    /// The shorthair's white belly patch is drawn more than twice the size of
    /// the cat, so an unclipped patch shows up twice over: as a patch bigger
    /// than what holds it, and as vertices sitting on the keyboard.
    #[test]
    fn the_belly_patch_is_clipped_to_the_cat() {
        let view = crate::physics::Motion::new().update(0.0);
        let head = Head::new(&view);
        let body = Body::new(&view);
        let silhouette = body_outline(&head, &body, &view);
        let silhouette_area = geom::signed_area(&silhouette).abs();

        let parts = painted(crate::palette::CoatTheme::Shorthair);
        let patch = parts
            .iter()
            .filter(|part| part.tone == Tone::CoatPatch)
            .max_by(|left, right| part_area(left).total_cmp(&part_area(right)))
            .expect("the shorthair has a white patch");

        let area = part_area(patch);
        assert!(
            area <= silhouette_area * 1.02,
            "the belly patch covers {area} of a {silhouette_area} silhouette"
        );
        assert!(
            area > silhouette_area * 0.15,
            "the clip ate the patch: {area} of {silhouette_area}"
        );
        for point in &patch.outline {
            assert!(
                geom::contains(&silhouette, *point)
                    || distance_to_outline(*point, &silhouette) < 0.05,
                "{point:?} is off the cat"
            );
        }
    }

    /// A turned head has to carry its stripes: the marks are projected through
    /// the same sphere as the face, so turning is not allowed to leave them
    /// behind or push them off the skull.
    #[test]
    fn the_marks_follow_the_head_when_it_turns() {
        let mut motion = crate::physics::Motion::new();
        motion.look_at(2000.0, 126.0, 184.0, 126.0);
        let mut view = motion.update(0.0);
        for _ in 0..400 {
            view = motion.update(1.0 / 60.0);
        }
        assert!(
            view.yaw > 0.55,
            "the cat should be looking well to the right, yaw {}",
            view.yaw
        );

        let head = Head::new(&view);
        let body = Body::new(&view);
        let silhouette = body_outline(&head, &body, &view);
        let palette = Palette::new(crate::palette::Appearance {
            coat: crate::palette::CoatTheme::OrangeWhite,
            keyboard: crate::palette::KeyboardTheme::ClassicMilk,
            eyes: crate::palette::EyeTheme::NeonChartreuse,
        });
        let parts = crate::painter_parts_live(
            &palette,
            &view,
            motion.press(),
            motion.badges(),
            motion.sparkles(),
        );
        let mut marks = 0;
        for part in parts.iter().filter(|part| MARK_TONES.contains(&part.tone)) {
            marks += 1;
            for point in &part.outline {
                assert!(
                    geom::contains(&silhouette, *point)
                        || distance_to_outline(*point, &silhouette) < 0.05,
                    "{point:?} left the cat once the head turned"
                );
            }
        }
        assert!(marks > 0, "no mark survived the turn");
    }

    #[test]
    fn every_legend_on_the_deck_has_a_glyph() {
        // A legend with no cell is skipped silently, which leaves a cap that is
        // drawn but blank. This is a real regression: the space bar once had no
        // glyph because the reference spells it lowercase and the atlas carried
        // capitals only.
        let mut missing = Vec::new();
        for cap in keycaps() {
            for character in legend_for(cap.key).chars() {
                if crate::legend_glyphs::coverage(character).is_none() {
                    missing.push(format!("{:?} in {:?}", character, legend_for(cap.key)));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "legends with no glyph cell: {missing:?}"
        );
    }

    #[test]
    fn the_symbol_legends_are_dense_enough_to_read() {
        // A legend is eight device pixels tall on the panel, and an outlined
        // arrow at that size is a hairline. The bake darkens the stems; this is
        // the guard that it still leaves a mark rather than a ghost.
        for &symbol in SYMBOLS {
            let cell = crate::legend_glyphs::coverage(symbol).expect("symbol in the atlas");
            let dots = cell.iter().filter(|byte| **byte > 128).count() as u32;
            let rows = (0..crate::legend_glyphs::CELL)
                .filter(|row| {
                    let start = (row * crate::legend_glyphs::CELL) as usize;
                    cell[start..start + crate::legend_glyphs::CELL as usize]
                        .iter()
                        .any(|byte| *byte > 40)
                })
                .count() as u32;
            assert!(dots >= 12, "{symbol:?} has only {dots} solid texels");
            assert!(rows >= 4, "{symbol:?} only uses {rows} rows");
        }
    }

    #[test]
    fn a_legend_is_printed_the_way_the_deck_faces() {
        // The reference draws its deck turned to the cat and turns every legend
        // with it, so from the viewer's side the glyphs read upside down. The
        // quad is placed in cap space and reflected in both axes - the top of
        // the quad therefore carries the *bottom* of the cell. If that flips,
        // the deck stops matching the reference; if it flips by accident, every
        // word on it reads backwards.
        let corners = [
            Pt::new(0.0, 10.0),
            Pt::new(10.0, 10.0),
            Pt::new(10.0, 20.0),
            Pt::new(0.0, 20.0),
        ];
        let mut parts = Vec::new();
        push_legends(&mut parts, corners, "A", 0.5);
        let part = parts.first().expect("one quad per character");
        let cell = Palette::legend_cell('A').expect("A is in the atlas");
        let cell_top = cell[1];
        let cell_bottom = cell[1] + cell[3];

        let highest = part
            .outline
            .iter()
            .zip(&part.uv)
            .min_by(|a, b| a.0.y.total_cmp(&b.0.y))
            .expect("vertices");
        let lowest = part
            .outline
            .iter()
            .zip(&part.uv)
            .max_by(|a, b| a.0.y.total_cmp(&b.0.y))
            .expect("vertices");
        let (want_high, want_low) = if LEGENDS_FACE_THE_CAT {
            (cell_bottom, cell_top)
        } else {
            (cell_top, cell_bottom)
        };

        assert!(
            (highest.1[1] - want_high).abs() < 1e-6,
            "the top of the quad reads v={}, the deck faces the cat: {LEGENDS_FACE_THE_CAT}",
            highest.1[1]
        );
        assert!(
            (lowest.1[1] - want_low).abs() < 1e-6,
            "the bottom of the quad reads v={}, the deck faces the cat: {LEGENDS_FACE_THE_CAT}",
            lowest.1[1]
        );

        // The quad is the whole cell, and a cell is taller than the capital it
        // holds: at 5.2 the em is 3.72 tall, so the square is 5.95 canvas
        // pixels and the ink lands on the eight device pixels the reference
        // asks for.
        let quad_height = (lowest.0.y - highest.0.y).abs();
        assert!(
            (quad_height - 5.95).abs() < 0.2,
            "the cell should span 5.95 canvas pixels, spans {quad_height}"
        );
    }

    #[test]
    fn a_word_fits_the_cap_it_is_spelled_on() {
        // The reference sets a word at 3.9 with no squeeze and no shrink, and
        // relies on the cap being wide enough - the old code squeezed the glyphs
        // instead, which is why "ESC" came out narrower than the face draws it.
        // A one-unit cap here is about twelve and a half canvas pixels inside
        // its border, and the space bar is a six unit cap at forty-seven.
        for (word, cap_width) in [
            ("ESC", 12.5),
            ("Ctrl", 12.5),
            ("Alt", 12.5),
            ("Win", 12.5),
            ("space", 47.0),
        ] {
            let width = legend_width(word);
            assert!(
                width < cap_width,
                "{word:?} sets {width} wide on a {cap_width} wide cap"
            );
        }
    }

    /// The sweep is painted as bands cut between the board's own edges, so none
    /// of them can land on the case, the table or the wallpaper behind it.
    #[test]
    fn the_sweep_stays_on_the_board() {
        let deck = deck_quad(DECK_INSET_U, DECK_INSET_V, 0.0);
        let marquee = Marquee::new(0.35);
        let mut cuts: Vec<f32> = (0..=32).map(|step| step as f32 / 32.0).collect();
        cuts.push(marquee.head);
        cuts.sort_by(f32::total_cmp);
        let spans: Vec<(Pt, Pt)> = cuts
            .iter()
            .filter_map(|cut| deck_span(&deck, &marquee, *cut))
            .collect();
        assert_eq!(spans.len(), cuts.len(), "a cut missed the board entirely");
        for pair in spans.windows(2) {
            for point in [pair[0].0, pair[0].1, pair[1].1, pair[1].0] {
                assert!(
                    geom::contains(&deck, point) || distance_to_outline(point, &deck) < 0.05,
                    "{point:?} landed off the board"
                );
            }
        }
    }

    /// The wave itself: full strength at the head, nothing ahead of it, and a
    /// tail that has died by the time it is a third of the board behind.
    #[test]
    fn the_light_is_brightest_at_its_head() {
        let marquee = Marquee::new(0.35);
        assert!((marquee.strength(0.35) - 1.0).abs() < 1.0e-5);
        assert!(marquee.strength(0.30) < 0.75, "the head is too broad");
        assert!(
            marquee.strength(0.40) < 0.01,
            "the light ran ahead of its head"
        );
        assert!(marquee.strength(0.90) < 0.05, "the tail is too long");
    }

    /// Caps are lit by where they sit rather than by a switch: at any phase some
    /// are painted from the sweep's table and the rest keep their own colour.
    #[test]
    fn the_sweep_lights_some_keycaps_and_not_others() {
        let view = CatView {
            marquee_phase: 0.35,
            ..CatView::rest()
        };
        let parts = painted_pose(crate::palette::CoatTheme::ClassicBlack, &view);
        let lit = parts
            .iter()
            .filter(|part| part.tone == Tone::KeyFill && !part.uv.is_empty())
            .count();
        let total = keycaps().len();
        assert!(lit > 0, "the sweep lit nothing at all");
        assert!(
            lit < total,
            "the sweep lit the whole board: {lit} of {total}"
        );
    }

    /// At full reach the tail's spine ends on the point the physics asked for,
    /// which is a keycap's centre - not near it.
    #[test]
    fn a_reaching_tail_ends_on_the_key_it_was_sent_to() {
        let target = Pt::new(248.0, 302.0);
        let mut parts = Vec::new();
        push_tail(
            &mut parts,
            &CatView {
                tail_reach: 1.0,
                tail_tip: target,
                ..CatView::rest()
            },
        );
        // The last part is the disc that rounds the stroke's end, and it is
        // centred on the tip.
        let cap = parts
            .last()
            .expect("the tail drew something")
            .outline
            .clone();
        for point in cap {
            let gap = ((point.x - target.x).powi(2) + (point.y - target.y).powi(2)).sqrt();
            assert!(gap < 6.0, "{point:?} is {gap} off the key");
        }
    }

    /// A tail that is reaching is drawn once, and it is drawn among the front
    /// parts: the belly sits exactly where the tail has to cross to reach the
    /// board, so a tail left in its idle slot would be half hidden.
    #[test]
    fn a_reaching_tail_is_drawn_in_front_and_only_once() {
        let target = Pt::new(248.0, 302.0);
        let view = CatView {
            tail_reach: 1.0,
            tail_tip: target,
            ..CatView::rest()
        };
        assert!(tail_in_front(&view), "the tail is at full reach");
        assert!(
            !tail_in_front(&CatView::rest()),
            "an idle tail stays at rest"
        );

        let parts = painted_pose(crate::palette::CoatTheme::ClassicBlack, &view);
        // The spine and the disc that caps it both end at the tip, so counting
        // the parts that touch the key counts the tail's own end.
        let at_the_key = parts
            .iter()
            .filter(|part| {
                part.outline.iter().any(|point| {
                    (point.x - target.x).abs() < 6.0 && (point.y - target.y).abs() < 6.0
                })
            })
            .count();
        assert_eq!(at_the_key, 2, "the tail's end is drawn {at_the_key} times");

        // Drawn after the body: the reference lifts the whole tail in front of
        // the cat while it types, and the last body part is what it has to clear.
        let end = parts
            .iter()
            .rposition(|part| {
                part.outline.iter().any(|point| {
                    (point.x - target.x).abs() < 6.0 && (point.y - target.y).abs() < 6.0
                })
            })
            .expect("the tail ends somewhere");
        assert!(
            end > parts.len() - 8,
            "the tail is at {end} of {} parts, so it is behind something it should cover",
            parts.len()
        );
    }

    /// Curling up is a change of shape, not of colour: the cat has to end up
    /// shorter and wider than the one that was sitting there, or it is just a
    /// cat with its head down.
    #[test]
    fn a_curled_cat_is_shorter_and_wider_than_a_sitting_one() {
        let shape = |view: &CatView| {
            let outline = body_outline(&Head::new(view), &Body::new(view), view);
            let mut bounds = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
            for point in &outline {
                bounds = (
                    bounds.0.min(point.x),
                    bounds.1.max(point.x),
                    bounds.2.min(point.y),
                    bounds.3.max(point.y),
                );
            }
            (bounds.1 - bounds.0, bounds.3 - bounds.2)
        };

        let (sitting_w, sitting_h) = shape(&CatView::rest());
        let curled = CatView {
            lie: 1.0,
            ..CatView::rest()
        };
        let (curled_w, curled_h) = shape(&curled);
        assert!(
            curled_h < sitting_h * 0.85,
            "the curled cat is {curled_h} tall against {sitting_h}"
        );
        assert!(
            curled_w > sitting_w,
            "the curled cat is {curled_w} wide against {sitting_w}"
        );
        // The whole point of the taller-but-narrower pair above: a ball.
        assert!(
            curled_h / curled_w < sitting_h / sitting_w,
            "the curl did not square the cat up: {curled_w}x{curled_h}"
        );
        assert!(tail_in_front(&curled), "a curled tail belongs in front");
    }

    /// The centre of a part, as the mean of its outline - close enough to tell
    /// which of the cat's paws a piece of geometry is.
    fn middle_of(part: &Part) -> Pt {
        let count = part.outline.len() as f32;
        let (x, y) = part
            .outline
            .iter()
            .fold((0.0, 0.0), |sum, point| (sum.0 + point.x, sum.1 + point.y));
        Pt::new(x / count, y / count)
    }

    /// A kicked foot is drawn out of the haunch and lands on the key the physics
    /// sent it to, and the tucked paw it replaces goes away so the two do not
    /// pile up on top of each other.
    #[test]
    fn a_kicked_foot_is_painted_out_of_the_haunch() {
        let target = Pt::new(248.0, 302.0);
        let view = CatView {
            foot_reach: 1.0,
            foot_tip: target,
            ..CatView::rest()
        };
        let parts = painted_pose(crate::palette::CoatTheme::ClassicBlack, &view);

        let paw = parts
            .iter()
            .filter(|part| part.tone == Tone::Paw)
            .map(middle_of)
            .min_by(|left, right| {
                let near = |p: Pt| (p.x - target.x).powi(2) + (p.y - target.y).powi(2);
                near(*left).total_cmp(&near(*right))
            })
            .expect("the foot has a paw");
        let drift = ((paw.x - target.x).powi(2) + (paw.y - target.y).powi(2)).sqrt();
        assert!(
            drift < 2.0,
            "the painted paw is {drift} from the kick point"
        );

        // The right haunch's own tucked paw is gone; the left one is not.
        let body = Body::new(&view);
        let hidden = body.point(26.5, 8.5);
        let kept = body.point(-26.5, 8.5);
        for part in parts.iter().filter(|part| part.tone == Tone::Paw) {
            let middle = middle_of(part);
            let to_hidden = ((middle.x - hidden.x).powi(2) + (middle.y - hidden.y).powi(2)).sqrt();
            assert!(
                to_hidden > 3.0,
                "a paw is still tucked under the kicking haunch at {middle:?}"
            );
        }
        assert!(
            parts
                .iter()
                .filter(|part| part.tone == Tone::Paw)
                .any(|part| {
                    let middle = middle_of(part);
                    ((middle.x - kept.x).powi(2) + (middle.y - kept.y).powi(2)).sqrt() < 3.0
                }),
            "the quiet hind paw went away too"
        );
    }

    /// A foot that is still under the haunch paints nothing: the haunch already
    /// covers that spot, and a leg there would be a lump on the cat's hip.
    /// A palette for the leg tests, which only care about the coat.
    fn palette_of(coat: crate::palette::CoatTheme) -> Palette {
        Palette::new(crate::palette::Appearance {
            coat,
            keyboard: crate::palette::KeyboardTheme::ClassicMilk,
            eyes: crate::palette::EyeTheme::NeonChartreuse,
        })
    }

    /// The vertical span of a group of parts.
    fn span(parts: &[&Part]) -> (f32, f32) {
        let top = parts
            .iter()
            .flat_map(|part| part.outline.iter())
            .map(|point| point.y)
            .fold(f32::MAX, f32::min);
        let bottom = parts
            .iter()
            .flat_map(|part| part.outline.iter())
            .map(|point| point.y)
            .fold(f32::MIN, f32::max);
        (top, bottom)
    }

    #[test]
    fn a_resting_leg_stands_on_the_board() {
        let view = CatView::rest();
        let body = Body::new(&view);
        let mut parts = Vec::new();
        push_tucked_leg(
            &mut parts,
            &palette_of(crate::palette::CoatTheme::ClassicBlack),
            &body,
            -1.0,
        );

        // Two creases, one down each side of the leg: the reference's only way
        // of drawing a leg whose colour is the coat's own.
        let creases: Vec<&Part> = parts
            .iter()
            .filter(|part| part.tone == Tone::Crease)
            .collect();
        assert_eq!(
            creases.len(),
            2,
            "a leg is two creases, not {}",
            creases.len()
        );
        let (top, bottom) = span(&creases);
        assert!(
            (top - (SEAT.y - 30.0)).abs() < 5.0,
            "the crease starts at {top}, not at the chest line"
        );
        assert!(
            (bottom - (SEAT.y + 11.0)).abs() < 3.0,
            "the crease ends at {bottom}, which is not the board"
        );
    }

    #[test]
    fn only_the_tabbies_paint_their_legs_white() {
        let view = CatView::rest();
        let body = Body::new(&view);
        let painted_for = |coat| {
            let mut parts = Vec::new();
            push_tucked_leg(&mut parts, &palette_of(coat), &body, 1.0);
            parts
        };

        // A black cat's leg is the cat's own colour, so the shape is not drawn
        // at all - a fill would only leave a seam. A tabby's legs are white, so
        // its shape has to be painted.
        let black = painted_for(crate::palette::CoatTheme::ClassicBlack);
        let tabby = painted_for(crate::palette::CoatTheme::Shorthair);
        assert_eq!(
            tabby.len(),
            black.len() + 1,
            "the tabby's leg shape is not painted"
        );

        // The one extra part is the leg itself: it runs the whole length of the
        // creases rather than sitting at the paw.
        let leg = tabby
            .iter()
            .find(|part| part.outline.len() > 30)
            .expect("the tabby's leg is a full outline");
        let (top, bottom) = span(&[leg]);
        let (crease_top, crease_bottom) = span(
            &black
                .iter()
                .filter(|part| part.tone == Tone::Crease)
                .collect::<Vec<_>>(),
        );
        assert!((top - crease_top).abs() < 6.0, "the leg starts at {top}");
        assert!(
            (bottom - crease_bottom).abs() < 8.0,
            "the leg ends at {bottom}, well past the creases at {crease_bottom}"
        );
    }

    #[test]
    fn a_reaching_arm_narrows_towards_its_paw() {
        let shoulder = Pt::new(164.0, 177.0);
        let paw = Pt::new(206.0, 246.0);
        let mut parts = Vec::new();
        push_limb(&mut parts, shoulder, Pt::new(185.0, 205.0), paw, 19.0, 13.5);

        let arm = &parts[0];
        assert_eq!(arm.tone, Tone::Body, "the arm is drawn in the coat");
        let spread = |from: f32, to: f32| {
            let xs: Vec<f32> = arm
                .outline
                .iter()
                .filter(|point| point.y >= from && point.y <= to)
                .map(|point| point.x)
                .collect();
            let low = xs.iter().copied().fold(f32::MAX, f32::min);
            let high = xs.iter().copied().fold(f32::MIN, f32::max);
            high - low
        };
        let at_shoulder = spread(shoulder.y, shoulder.y + 4.0);
        let at_paw = spread(paw.y - 4.0, paw.y);
        assert!(
            at_shoulder > at_paw + 2.0,
            "the arm is as wide at the paw ({at_paw}) as at the shoulder ({at_shoulder})"
        );
    }

    #[test]
    fn a_tucked_foot_paints_nothing() {
        let rest = painted_pose(crate::palette::CoatTheme::ClassicBlack, &CatView::rest());
        let almost = CatView {
            foot_reach: 0.02,
            ..CatView::rest()
        };
        assert_eq!(
            painted_pose(crate::palette::CoatTheme::ClassicBlack, &almost).len(),
            rest.len(),
            "a foot that has not left the haunch still painted a leg"
        );
    }
}
