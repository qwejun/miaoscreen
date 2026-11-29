//! Paths, flattened and tessellated.
//!
//! The reference renderer fills GDI+ paths and strokes GDI+ lines; this one has
//! to hand triangles to a contract that knows nothing about curves. So every
//! curve is flattened to a polyline at a fixed step count, every stroke becomes
//! the outline polygon a pen of that width would leave behind, and the result is
//! ear-clipped into a triangle list.
//!
//! Winding matters only here. `triangulate` normalises the outline to positive
//! signed area first, so a caller may hand in a shape traced either way and get
//! the same triangles back.

/// A point in canvas space: pixels, `y` increasing downwards, origin top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

impl Pt {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy)
    }

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    fn cross(self, other: Self) -> f32 {
        self.x * other.y - self.y * other.x
    }

    fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    fn scale(self, factor: f32) -> Self {
        Self::new(self.x * factor, self.y * factor)
    }
}

/// A closed outline. Not necessarily convex: ear clipping handles both.
pub type Poly = Vec<Pt>;

/// How many line segments one curve is flattened into. The reference uses
/// fourteen for its rounded rectangles; twelve keeps a 360 px cat smooth at the
/// panel's resolution while keeping the triangle count per part small enough to
/// travel every frame.
const CURVE_STEPS: usize = 14;
const POINT_EPSILON: f32 = 0.02;

/// Appends a cubic Bézier, including its end point.
pub fn cubic(out: &mut Poly, p0: Pt, p1: Pt, p2: Pt, p3: Pt) {
    for step in 1..=CURVE_STEPS {
        let t = step as f32 / CURVE_STEPS as f32;
        out.push(cubic_at(p0, p1, p2, p3, t));
    }
}

/// Appends a quadratic Bézier, including its end point.
pub fn quad(out: &mut Poly, p0: Pt, p1: Pt, p2: Pt) {
    for step in 1..=CURVE_STEPS {
        let t = step as f32 / CURVE_STEPS as f32;
        out.push(quad_at(p0, p1, p2, t));
    }
}

pub fn cubic_at(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f32) -> Pt {
    let mt = 1.0 - t;
    let a = mt * mt * mt;
    let b = 3.0 * mt * mt * t;
    let c = 3.0 * mt * t * t;
    let d = t * t * t;
    Pt::new(
        p0.x * a + p1.x * b + p2.x * c + p3.x * d,
        p0.y * a + p1.y * b + p2.y * c + p3.y * d,
    )
}

pub fn quad_at(p0: Pt, p1: Pt, p2: Pt, t: f32) -> Pt {
    let mt = 1.0 - t;
    Pt::new(
        mt * mt * p0.x + 2.0 * mt * t * p1.x + t * t * p2.x,
        mt * mt * p0.y + 2.0 * mt * t * p1.y + t * t * p2.y,
    )
}

pub fn ellipse(center: Pt, rx: f32, ry: f32) -> Poly {
    let segments = CURVE_STEPS * 2;
    (0..segments)
        .map(|step| {
            let angle = step as f32 / segments as f32 * std::f32::consts::TAU;
            Pt::new(center.x + angle.cos() * rx, center.y + angle.sin() * ry)
        })
        .collect()
}

/// The part of an ellipse a horizontal lid edge has not covered yet.
///
/// The reference closes an eye by clipping it to a band anchored on the lower
/// rim, so a half-shut eye stays full width and flat on top. Squashing the
/// ellipse to the same height instead would taper it to points and let the
/// pupil spill out through the lid, which is what the reference's clip exists
/// to prevent - clipping the pupil with the same edge avoids it here.
pub fn ellipse_below(center: Pt, rx: f32, ry: f32, top: f32) -> Poly {
    if ry <= 0.0 || rx <= 0.0 || top <= center.y - ry {
        return ellipse(center, rx, ry);
    }
    let t = (top - center.y) / ry;
    if t >= 1.0 {
        return Vec::new();
    }
    // Walk the arc that is still uncovered, from the right end of the edge
    // around the bottom to the left end; the closing edge is the chord.
    let segments = CURVE_STEPS * 2;
    let edge = t.clamp(-1.0, 1.0).asin();
    let span = std::f32::consts::PI - 2.0 * edge;
    (0..=segments)
        .map(|step| {
            let angle = edge + span * step as f32 / segments as f32;
            Pt::new(center.x + angle.cos() * rx, center.y + angle.sin() * ry)
        })
        .collect()
}

/// A circular arc, usable as the rim of a tucked paw.
pub fn arc(center: Pt, radius: f32, start_deg: f32, sweep_deg: f32) -> Poly {
    let segments = CURVE_STEPS;
    (0..=segments)
        .map(|step| {
            let angle = (start_deg + sweep_deg * step as f32 / segments as f32).to_radians();
            Pt::new(
                center.x + angle.cos() * radius,
                center.y + angle.sin() * radius,
            )
        })
        .collect()
}

/// The outline a round-capped pen of `width` would leave along `points`.
///
/// One polygon rather than a quad strip, because the parts downstream are filled
/// paths: a self-overlapping strip would double-blend wherever the pen turned
/// sharply, and the whiskers turn sharply.
pub fn stroke(points: &[Pt], width: f32) -> Poly {
    let path = dedupe(points);
    if path.len() < 2 || width <= 0.0 {
        return Vec::new();
    }
    let half = width * 0.5;
    let mut outline = Vec::with_capacity(path.len() * 2 + 16);

    let mut normals = Vec::with_capacity(path.len());
    for index in 0..path.len() {
        let previous = if index == 0 {
            path[index]
        } else {
            path[index - 1]
        };
        let next = if index + 1 == path.len() {
            path[index]
        } else {
            path[index + 1]
        };
        let direction = next.sub(previous);
        let length = direction.length();
        let unit = if length <= f32::EPSILON {
            Pt::new(0.0, 1.0)
        } else {
            direction.scale(1.0 / length)
        };
        normals.push(Pt::new(-unit.y, unit.x));
    }

    for (point, normal) in path.iter().zip(&normals) {
        outline.push(point.offset(normal.x * half, normal.y * half));
    }
    push_cap(
        &mut outline,
        *path.last().expect("two or more points"),
        *normals.last().expect("same length"),
        half,
    );
    for (point, normal) in path.iter().zip(&normals).rev() {
        outline.push(point.offset(-normal.x * half, -normal.y * half));
    }
    push_cap(&mut outline, path[0], normals[0].scale(-1.0), half);
    outline
}

/// Half a circle around `center`, running from `inward` through its normal.
fn push_cap(outline: &mut Poly, center: Pt, inward: Pt, half: f32) {
    let start = inward.y.atan2(inward.x);
    let steps = 6;
    for step in 1..steps {
        let angle = start + std::f32::consts::PI * step as f32 / steps as f32;
        outline.push(Pt::new(
            center.x + angle.cos() * half,
            center.y + angle.sin() * half,
        ));
    }
}

/// Drops points that would make a degenerate edge.
pub fn dedupe(points: &[Pt]) -> Poly {
    let mut out: Poly = Vec::with_capacity(points.len());
    for point in points {
        if out.last().is_none_or(|last| {
            (point.x - last.x).abs() > POINT_EPSILON || (point.y - last.y).abs() > POINT_EPSILON
        }) {
            out.push(*point);
        }
    }
    out
}

pub fn signed_area(points: &[Pt]) -> f32 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for index in 0..points.len() {
        let current = points[index];
        let next = points[(index + 1) % points.len()];
        sum += current.cross(next);
    }
    sum * 0.5
}

/// The part of `subject` that lies inside `clip`, as one closed outline per
/// disjoint piece.
///
/// The reference hands its coat marks to GDI+ under `SetClip(silhouette)`, and
/// the marks are drawn as if that clip were free - the white belly patch of the
/// shorthair is more than twice the area of the cat it sits on. A triangle
/// contract has no clip state, so the intersection is computed here instead.
///
/// Both outlines are split at every crossing, each piece is kept if its midpoint
/// is inside the other shape, and the survivors are stitched back into loops.
/// That is a boolean intersection without any general polygon machinery: the
/// shapes involved are a smooth silhouette and a handful of blobs, so the
/// degenerate cases a full Weiler-Atherton would have to handle - shared edges,
/// touching vertices - do not arise.
pub fn clip(subject: &[Pt], clip: &[Pt]) -> Vec<Poly> {
    let mut subject = dedupe(subject);
    let mut clip = dedupe(clip);
    if subject.len() < 3 || clip.len() < 3 {
        return Vec::new();
    }
    // Both traversed the same way, so the kept pieces of each run along the
    // boundary of the result in the same direction and can be stitched.
    if signed_area(&subject) < 0.0 {
        subject.reverse();
    }
    if signed_area(&clip) < 0.0 {
        clip.reverse();
    }

    let mut edges: Vec<(Pt, Pt)> = Vec::new();
    push_inside_edges(&mut edges, &subject, &clip);
    push_inside_edges(&mut edges, &clip, &subject);
    stitch(edges)
}

/// Every sub-segment of `piece` that `other` contains, split at the crossings.
fn push_inside_edges(out: &mut Vec<(Pt, Pt)>, piece: &[Pt], other: &[Pt]) {
    for index in 0..piece.len() {
        let a = piece[index];
        let b = piece[(index + 1) % piece.len()];
        let mut cuts: Vec<f32> = Vec::new();
        for pair in 0..other.len() {
            let c = other[pair];
            let d = other[(pair + 1) % other.len()];
            if let Some(t) = crossing(a, b, c, d) {
                cuts.push(t);
            }
        }
        cuts.push(0.0);
        cuts.push(1.0);
        cuts.sort_by(|left, right| left.partial_cmp(right).expect("finite params"));
        cuts.dedup_by(|left, right| (*left - *right).abs() < 1e-5);

        for window in cuts.windows(2) {
            let (start, end) = (window[0], window[1]);
            if end - start < 1e-5 {
                continue;
            }
            let from = lerp(a, b, start);
            let to = lerp(a, b, end);
            let middle = lerp(a, b, (start + end) * 0.5);
            if contains(other, middle) {
                out.push((from, to));
            }
        }
    }
}

fn lerp(a: Pt, b: Pt, t: f32) -> Pt {
    Pt::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// Where `a -> b` crosses `c -> d`, as a parameter along `a -> b`.
fn crossing(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<f32> {
    let r = b.sub(a);
    let s = d.sub(c);
    let denominator = r.cross(s);
    if denominator.abs() < 1e-9 {
        return None;
    }
    let offset = c.sub(a);
    let t = offset.cross(s) / denominator;
    let u = offset.cross(r) / denominator;
    // Endpoints count as crossings on both sides, so a vertex that lands
    // exactly on an edge still splits it; the duplicate is removed by the
    // parameter dedupe.
    ((-1e-6..=1.0 + 1e-6).contains(&t) && (-1e-6..=1.0 + 1e-6).contains(&u))
        .then(|| t.clamp(0.0, 1.0))
}

/// Even-odd containment, the rule both the reference's fill and this one use.
pub fn contains(polygon: &[Pt], point: Pt) -> bool {
    let mut inside = false;
    for index in 0..polygon.len() {
        let a = polygon[index];
        let b = polygon[(index + 1) % polygon.len()];
        if (a.y > point.y) != (b.y > point.y) {
            let at = a.x + (point.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if at > point.x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Chains directed edges head-to-tail into closed loops.
///
/// An edge whose head has no matching tail is dropped along with the run that
/// led to it: that only happens when the input had a tangent touch, and a
/// dropped sliver is better than a loop that closes across the cat.
fn stitch(edges: Vec<(Pt, Pt)>) -> Vec<Poly> {
    const JOIN: f32 = 0.02;
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();

    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let origin = edges[start].0;
        let mut loop_points = vec![origin];
        let mut cursor = edges[start].1;

        loop {
            if (cursor.x - origin.x).abs() <= JOIN && (cursor.y - origin.y).abs() <= JOIN {
                break;
            }
            loop_points.push(cursor);
            let Some(next) = edges.iter().enumerate().position(|(index, edge)| {
                !used[index]
                    && (edge.0.x - cursor.x).abs() <= JOIN
                    && (edge.0.y - cursor.y).abs() <= JOIN
            }) else {
                loop_points.clear();
                break;
            };
            used[next] = true;
            cursor = edges[next].1;
        }

        if loop_points.len() >= 3 && signed_area(&loop_points).abs() > 0.5 {
            loops.push(loop_points);
        }
    }
    loops
}

/// Ear clipping. Returns triangles as indices into `outline`.
///
/// The outline is normalised in place - duplicate points dropped, winding made
/// positive - and the caller must use the same vector for its vertices, because
/// the returned indices address it. A shape that fails to clip (self-intersecting,
/// or with a pinch the ear test cannot resolve) falls back to a fan over whatever
/// is left, so one bad outline does not make a frame vanish.
pub fn triangulate(outline: &mut Poly) -> Vec<[u16; 3]> {
    *outline = dedupe(outline);
    if outline.len() < 3 || outline.len() > u16::MAX as usize {
        return Vec::new();
    }
    if signed_area(outline) < 0.0 {
        outline.reverse();
    }

    let points = &*outline;
    let mut remaining: Vec<usize> = (0..points.len()).collect();
    let mut triangles = Vec::with_capacity(outline.len().saturating_sub(2));
    let mut guard = outline.len() * outline.len() + 8;

    while remaining.len() > 3 && guard > 0 {
        guard -= 1;
        let count = remaining.len();
        let mut clipped = false;
        for position in 0..count {
            let previous = remaining[(position + count - 1) % count];
            let current = remaining[position];
            let next = remaining[(position + 1) % count];
            if !is_ear(points, &remaining, previous, current, next) {
                continue;
            }
            triangles.push([previous as u16, current as u16, next as u16]);
            remaining.remove(position);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }

    if remaining.len() == 3 {
        triangles.push([
            remaining[0] as u16,
            remaining[1] as u16,
            remaining[2] as u16,
        ]);
    } else if remaining.len() > 3 {
        for index in 1..remaining.len() - 1 {
            triangles.push([
                remaining[0] as u16,
                remaining[index] as u16,
                remaining[index + 1] as u16,
            ]);
        }
    }
    triangles
}

fn is_ear(
    outline: &[Pt],
    remaining: &[usize],
    previous: usize,
    current: usize,
    next: usize,
) -> bool {
    let a = outline[previous];
    let b = outline[current];
    let c = outline[next];
    if b.sub(a).cross(c.sub(b)) <= 1e-6 {
        return false;
    }
    !remaining
        .iter()
        .filter(|index| **index != previous && **index != current && **index != next)
        .any(|index| inside_triangle(outline[*index], a, b, c))
}

fn inside_triangle(point: Pt, a: Pt, b: Pt, c: Pt) -> bool {
    let d1 = b.sub(a).cross(point.sub(a));
    let d2 = c.sub(b).cross(point.sub(b));
    let d3 = a.sub(c).cross(point.sub(c));
    let has_negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_negative && has_positive)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(left: f32, top: f32, side: f32) -> Poly {
        vec![
            Pt::new(left, top),
            Pt::new(left + side, top),
            Pt::new(left + side, top + side),
            Pt::new(left, top + side),
        ]
    }

    fn total_area(loops: &[Poly]) -> f32 {
        loops.iter().map(|loop_| signed_area(loop_).abs()).sum()
    }

    /// A shape that already fits is handed back whole.
    #[test]
    fn a_smaller_shape_survives_a_larger_clip_untouched() {
        let inner = square(2.0, 2.0, 6.0);
        let outer = square(0.0, 0.0, 10.0);
        let kept = clip(&inner, &outer);
        assert_eq!(kept.len(), 1);
        assert!((total_area(&kept) - 36.0).abs() < 0.01, "{:?}", kept);
    }

    /// Half in, half out: the result is the inside half, and nothing is left
    /// outside the clip.
    #[test]
    fn a_clip_cuts_the_subject_at_the_boundary() {
        let subject = square(0.0, 0.0, 10.0);
        let half = vec![
            Pt::new(-5.0, -5.0),
            Pt::new(5.0, -5.0),
            Pt::new(5.0, 15.0),
            Pt::new(-5.0, 15.0),
        ];
        let kept = clip(&subject, &half);
        assert!((total_area(&kept) - 50.0).abs() < 0.5, "{:?}", kept);
        for loop_ in &kept {
            for point in loop_ {
                assert!(point.x <= 5.001, "{point:?} spilled past the clip");
            }
        }
    }

    /// A shape the clip does not reach contributes nothing rather than a stray
    /// loop.
    #[test]
    fn a_disjoint_subject_disappears() {
        let kept = clip(&square(50.0, 50.0, 5.0), &square(0.0, 0.0, 10.0));
        assert!(kept.is_empty(), "{kept:?}");
    }

    /// The clip itself may be concave, which is the case that matters here: the
    /// silhouette has a waist between the head and the haunches.
    #[test]
    fn a_concave_clip_keeps_only_what_is_inside_it() {
        // An L: a wide foot and a narrow leg, so the two halves cannot be
        // handled by one half-plane each.
        let ell = vec![
            Pt::new(-1.0, -1.0),
            Pt::new(5.0, -1.0),
            Pt::new(5.0, 5.0),
            Pt::new(11.0, 5.0),
            Pt::new(11.0, 11.0),
            Pt::new(-1.0, 11.0),
        ];
        assert!((signed_area(&ell) - 108.0).abs() < 0.01, "test fixture");
        let kept = clip(&square(0.0, 0.0, 10.0), &ell);
        // The L covers 5x5 of the square's bottom-left and 10x5 above it.
        assert!((total_area(&kept) - 75.0).abs() < 1.0, "{:?}", kept);
        for loop_ in &kept {
            for point in loop_ {
                assert!(
                    (-1.01..11.01).contains(&point.x) && (-1.01..11.01).contains(&point.y),
                    "{point:?} left the clip"
                );
            }
        }
    }

    /// The lid is what closes an eye, and it is a straight cut, not a squash:
    /// the uncovered part keeps its full width at the bottom and loses nothing
    /// but the top.
    #[test]
    fn a_lid_takes_the_top_of_an_ellipse_and_leaves_the_rest() {
        let whole = ellipse(Pt::new(0.0, 0.0), 10.0, 6.0);
        let area_whole = signed_area(&whole);

        // A lid above the eye covers nothing.
        let open = ellipse_below(Pt::new(0.0, 0.0), 10.0, 6.0, -6.0);
        assert!((signed_area(&open) - area_whole).abs() < 1.0);

        // A lid through the middle takes about half of it, and what is left is
        // still as wide as the eye was.
        let half = ellipse_below(Pt::new(0.0, 0.0), 10.0, 6.0, 0.0);
        let area_half = signed_area(&half);
        assert!(
            (area_half / area_whole - 0.5).abs() < 0.05,
            "half lid left {area_half} of {area_whole}"
        );
        let widest = half
            .iter()
            .fold(f32::MIN, |acc, point| acc.max(point.x.abs()));
        assert!((widest - 10.0).abs() < 0.5, "the eye narrowed to {widest}");

        // A lid past the far rim covers all of it - this is how a pupil that the
        // lid has swallowed stops being drawn rather than poking out above it.
        assert!(ellipse_below(Pt::new(0.0, 0.0), 10.0, 6.0, 6.5).is_empty());
    }
}
