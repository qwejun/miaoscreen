//! The skins, as data.
//!
//! KuroCat's four coats, three keyboards and six eye colours are not artwork:
//! each one is a handful of RGB constants in `CatRenderer.hpp`, and the shapes
//! underneath are shared. That is why they travel here as one palette rather than
//! as textures - and why every combination works for free once the painter takes
//! its colours from here.
//!
//! The render contract has no per-vertex colour, so a flat fill has to come from
//! a texture sample. This module therefore bakes one: a single row of swatches,
//! plus a ramp used for the one gradient in the set (the Siamese body). Every
//! vertex of a solid part carries the same uv - the centre of its swatch - so a
//! flat fill stays flat, and no two neighbouring swatches bleed into each other.

use crate::geom;

/// The body colours. Named as in the reference so a reader can compare side by
/// side with `CatCoatTheme`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoatTheme {
    ClassicBlack,
    Siamese,
    Shorthair,
    OrangeWhite,
}

impl CoatTheme {
    pub const ALL: [Self; 4] = [
        Self::ClassicBlack,
        Self::Siamese,
        Self::Shorthair,
        Self::OrangeWhite,
    ];

    /// The reference overlaps a stripe pattern onto these two coats.
    pub const fn patterned(self) -> bool {
        matches!(self, Self::Shorthair | Self::OrangeWhite)
    }

    /// Where this coat sits in [`CoatTheme::ALL`], for naming a file after it.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The coat's name as the reference spells it.
    ///
    /// Not translated: these are the names the skin chose for itself, the way a
    /// model package's own title is not translated either, and a translated
    /// coat name would name a colour rather than the look the user picked.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ClassicBlack => "Classic Black",
            Self::Siamese => "Siamese",
            Self::Shorthair => "Shorthair",
            Self::OrangeWhite => "Orange & White",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyboardTheme {
    ClassicMilk,
    MidnightHacker,
    RetroCream,
}

impl KeyboardTheme {
    pub const ALL: [Self; 3] = [Self::ClassicMilk, Self::MidnightHacker, Self::RetroCream];
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EyeTheme {
    NeonChartreuse,
    SiameseBlue,
    WarmAmber,
    IceCyan,
    SoftAmber,
    ReferenceHazel,
}

impl EyeTheme {
    pub const ALL: [Self; 6] = [
        Self::NeonChartreuse,
        Self::SiameseBlue,
        Self::WarmAmber,
        Self::IceCyan,
        Self::SoftAmber,
        Self::ReferenceHazel,
    ];
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Appearance {
    pub coat: CoatTheme,
    pub keyboard: KeyboardTheme,
    pub eyes: EyeTheme,
}

impl Default for Appearance {
    fn default() -> Self {
        // The pair the reference opens with.
        Self {
            coat: CoatTheme::ClassicBlack,
            keyboard: KeyboardTheme::ClassicMilk,
            eyes: EyeTheme::NeonChartreuse,
        }
    }
}

impl Appearance {
    /// One of the eighty-two looks the reference ships: four coats by three
    /// keyboards by six eye colours, minus the two coats whose eye colour is part
    /// of the coat (Siamese and the two patterned cats pin their own).
    pub const fn is_coherent(self) -> bool {
        !matches!(self.coat, CoatTheme::Siamese | CoatTheme::Shorthair)
            || matches!(self.eyes, EyeTheme::SiameseBlue | EyeTheme::ReferenceHazel)
    }

    /// The number of looks the four coats, three boards and six eye colours make
    /// together.
    pub const COUNT: u8 = 4 * 3 * 6;

    /// Where this look sits in the enumeration, for a configuration file that
    /// has to carry it and for naming the palette texture after it.
    pub const fn key(self) -> u8 {
        self.coat as u8 * 18 + self.keyboard as u8 * 6 + self.eyes as u8
    }

    /// The look a stored key names, or `None` for a number no build ever wrote.
    pub fn from_key(key: u8) -> Option<Self> {
        if key >= Self::COUNT {
            return None;
        }
        Some(Self {
            coat: CoatTheme::ALL[(key / 18) as usize],
            keyboard: KeyboardTheme::ALL[((key % 18) / 6) as usize],
            eyes: EyeTheme::ALL[(key % 6) as usize],
        })
    }
}

/// A straight-alpha RGBA pixel, matching what a PNG texture carries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    const fn translucent(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    const fn with_alpha(self, a: u8) -> Self {
        Self([self.0[0], self.0[1], self.0[2], a])
    }

    const fn fade(self, factor: f32) -> Self {
        self.with_alpha((self.0[3] as f32 * factor) as u8)
    }

    fn mix(self, other: Self, t: f32) -> Self {
        let channel = |index: usize| {
            let from = self.0[index] as f32;
            let to = other.0[index] as f32;
            (from + (to - from) * t).round().clamp(0.0, 255.0) as u8
        };
        Self([channel(0), channel(1), channel(2), channel(3)])
    }
}

/// What a painted shape is made of. The painter names a role, the palette knows
/// which colour this appearance puts there.
const TONE_COUNT: usize = 39;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum Tone {
    Body,
    Paw,
    EarTail,
    Crease,
    Outline,
    Whisker,
    Iris,
    Pupil,
    Sparkle,
    Shadow,
    DeckBase,
    DeckTop,
    KeyFill,
    KeyBorder,
    Accent,
    /// A keycap under a press, at three brightnesses. The reference blends the
    /// cap towards the eye colour by the press's remaining glow; the contract
    /// has no per-vertex colour, so the three stops are baked as swatches and
    /// the painter picks the nearest.
    KeyGlowSoft,
    KeyGlowMid,
    KeyGlowStrong,
    /// The backlit halo a pressed key casts on the board. The reference draws it
    /// as a radial gradient; a flat swatch row cannot, so the falloff is three
    /// stacked discs of increasing alpha.
    GlowHaloFar,
    GlowHaloMid,
    GlowHaloNear,
    /// The rim light along the tucked haunches, the same mint as the creases but
    /// feathered back, so it reads as a highlight rather than an outline.
    HindRim,
    /// The cap that lifts off the board on a press. The reference paints it the
    /// same warm white whatever theme is on, so a badge reads against a black
    /// board and a milk one alike.
    BadgeFace,
    /// The tabby markings. The reference's mark table carries its own colour and
    /// alpha per mark rather than following the coat, so these five are the
    /// table's five `(rgb, alpha)` pairs and nothing else: a soft and a strong
    /// grey stripe, the white patches both patterned coats share, the orange cap
    /// of the orange-and-white cat, and its brow.
    CoatStripeSoft,
    CoatStripeStrong,
    CoatPatch,
    CoatCap,
    CoatBrow,
    /// The nose and the closed mouth. Only the Siamese sets these two in the
    /// reference's palette; the other three coats leave them unset, and a coat
    /// with no nose is drawn with no nose rather than given a borrowed one.
    Nose,
    MouthLine,
    /// The open mouth of a yawn, in layers: the gullet, a shadow rounding its
    /// top, a deeper shadow inside that, the tongue and its highlight, the
    /// groove and curl on the tongue, the fangs, and the rim. The reference
    /// builds them as separate fills clipped to the mouth outline, so they are
    /// separate tones here for the same reason.
    YawnInner,
    YawnShadow,
    YawnDeep,
    Tongue,
    TongueTip,
    TongueGroove,
    Fang,
    YawnRimDark,
    YawnRimLight,
}

impl Tone {
    const ALL: [Self; TONE_COUNT] = [
        Self::Body,
        Self::Paw,
        Self::EarTail,
        Self::Crease,
        Self::Outline,
        Self::Whisker,
        Self::Iris,
        Self::Pupil,
        Self::Sparkle,
        Self::Shadow,
        Self::DeckBase,
        Self::DeckTop,
        Self::KeyFill,
        Self::KeyBorder,
        Self::Accent,
        Self::KeyGlowSoft,
        Self::KeyGlowMid,
        Self::KeyGlowStrong,
        Self::GlowHaloFar,
        Self::GlowHaloMid,
        Self::GlowHaloNear,
        Self::HindRim,
        Self::BadgeFace,
        Self::CoatStripeSoft,
        Self::CoatStripeStrong,
        Self::CoatPatch,
        Self::CoatCap,
        Self::CoatBrow,
        Self::Nose,
        Self::MouthLine,
        Self::YawnInner,
        Self::YawnShadow,
        Self::YawnDeep,
        Self::Tongue,
        Self::TongueTip,
        Self::TongueGroove,
        Self::Fang,
        Self::YawnRimDark,
        Self::YawnRimLight,
    ];

    const fn slot(self) -> usize {
        self as usize
    }
}

/// Swatches occupy the left of the top row, the gradient ramp the right of it.
///
/// Forty-eight slots rather than thirty-two because the yawn alone needs nine
/// tones. The row is still much narrower than the texture, which the legend
/// atlas sets, so nothing downstream moves when a tone is added here.
const SWATCH_SLOTS: usize = 48;
const RAMP_SLOTS: usize = 48;

/// Glyph cells per atlas row. The atlas is a plain grid under the swatch row:
/// thirteen cells of six columns fits the eighty-column texture, and the fifty
/// nine legends need five rows.
const GLYPH_COLS: u32 = 13;
const GLYPH_ROWS: u32 = (crate::glyphs::GLYPHS.len() as u32).div_ceil(GLYPH_COLS);

/// Badge cells, below the legend grid: the same characters at the resolution a
/// floating keycap needs. See [`crate::badge_glyphs`].
const BADGE_ROWS: u32 = crate::badge_glyphs::ROWS;

/// The keycap legends proper, under the badge block. See
/// [`crate::legend_glyphs`]: sixteen texels a side, eight bits of coverage,
/// baked from the face the reference prints them with.
const LEGEND_ROWS: u32 = crate::legend_glyphs::ROWS;

/// The marquee's table: a wheel of hues across, a ladder of strengths down.
///
/// The reference mixes this sweep per frame, with a `LinearGradientBrush` under
/// the caps and a `PathGradientBrush` at its head. A flat swatch cannot carry
/// either, but a table can: the hue and the strength are both asked for as
/// fractions, and bilinear filtering turns those fractions back into the
/// continuous gradient the reference painted - a hue that slides rather than
/// steps, and a tail whose exponential falloff stays smooth between samples.
const MARQUEE_HUES: u32 = 48;
/// Strengths along the tail. Sixteen keeps the sampling error of a curve this
/// smooth under a percent, which is well under what the panel can show.
const MARQUEE_ALPHA_ROWS: u32 = 16;
/// Strengths for the caps, which are opaque: how far the sweep has carried a cap
/// from its own colour towards the lit one.
const MARQUEE_CAP_ROWS: u32 = 8;
/// How much of the diagonal the tail is followed along before it is too faint to
/// paint, the alpha its head starts from, and how fast it falls off - all three
/// the reference's own (`mqWave`, `drawKeyboard`).
const MARQUEE_REACH: f32 = 0.75;
pub(crate) const MARQUEE_PEAK: f32 = 200.0;
pub(crate) const MARQUEE_FALLOFF: f32 = 0.125;
/// The sweep's colour: `hsvColor(head, 0.55, 1.0)` at full value.
const MARQUEE_SATURATION: f32 = 0.55;

const SWATCH_WIDTH: u32 = (SWATCH_SLOTS + RAMP_SLOTS) as u32;
const GLYPH_WIDTH: u32 = GLYPH_COLS * crate::glyphs::GLYPH_W;
const BADGE_WIDTH: u32 = crate::badge_glyphs::COLS * crate::badge_glyphs::CELL;
const LEGEND_WIDTH: u32 = crate::legend_glyphs::COLS * crate::legend_glyphs::CELL;

const fn widest(a: u32, b: u32) -> u32 {
    if a > b { a } else { b }
}

/// Wide enough for the widest of the blocks that make up the sheet. The swatch
/// row is one pixel tall, so it only fills the left of its row and the rest of
/// that row stays clear.
pub const TEXTURE_WIDTH: u32 = widest(
    widest(SWATCH_WIDTH, GLYPH_WIDTH),
    widest(BADGE_WIDTH, LEGEND_WIDTH),
);
/// One swatch row, then the hand-drawn legend grid, then the badge atlas, then
/// the printed legends, then the marquee's two tables. The panel uploads
/// whatever size this is, so growing the texture from a strip into a sheet needs
/// no protocol or device change — only the uvs that point into it.
const MARQUEE_TOP: u32 = 1
    + GLYPH_ROWS * crate::glyphs::GLYPH_H
    + BADGE_ROWS * crate::badge_glyphs::CELL
    + LEGEND_ROWS * crate::legend_glyphs::CELL;
const CAP_TOP: u32 = MARQUEE_TOP + MARQUEE_ALPHA_ROWS;
/// The colour-point dip: one column of cream fading into espresso, which the
/// pointed coats sample down the bottom half of their legs. A column is all a
/// gradient needs - it is not a table.
const SOCK_TOP: u32 = CAP_TOP + MARQUEE_CAP_ROWS;
const SOCK_ROWS: u32 = 24;

pub const TEXTURE_HEIGHT: u32 = SOCK_TOP + SOCK_ROWS;

const CAT_BLACK: Rgba = Rgba::rgb(22, 22, 24);
const CONTOUR_MINT: Rgba = Rgba::translucent(209, 235, 227, 194);
const WHISKER_WHITE: Rgba = Rgba::translucent(224, 230, 235, 174);
const SIAMESE_CREAM: Rgba = Rgba::rgb(241, 231, 213);
const SIAMESE_LATTE: Rgba = Rgba::rgb(221, 203, 177);
const SIAMESE_POINT: Rgba = Rgba::rgb(45, 33, 27);
const SIAMESE_OUTLINE: Rgba = Rgba::translucent(66, 48, 40, 224);
const SIAMESE_WHISKER: Rgba = Rgba::translucent(92, 69, 56, 174);
const PAPER_WHITE: Rgba = Rgba::rgb(242, 238, 228);

pub struct Palette {
    appearance: Appearance,
    swatches: [Rgba; TONE_COUNT],
    ramp: [Rgba; RAMP_SLOTS],
}

impl Palette {
    pub fn new(appearance: Appearance) -> Self {
        let mut palette = Self {
            appearance,
            swatches: [CAT_BLACK; TONE_COUNT],
            ramp: [SIAMESE_CREAM; RAMP_SLOTS],
        };
        for tone in Tone::ALL {
            let colour = palette.tone_colour(tone);
            palette.swatches[tone.slot()] = colour;
        }
        palette.sample_ramp();
        palette
    }

    pub const fn appearance(&self) -> Appearance {
        self.appearance
    }

    /// Whether this coat's legs are painted a colour of their own.
    ///
    /// The reference leaves a coat's legs unpainted when they are the coat
    /// itself - black is black, and the Siamese leg is the cream body with a
    /// dark sock over the paw - and paints them white on the tabbies, whose
    /// white legs are the one part of the cat that is not their body colour.
    pub fn legs_are_white(&self) -> bool {
        self.appearance.coat.patterned()
    }

    /// The uv of a solid fill: the centre of its swatch, so linear filtering
    /// cannot pull a neighbour's colour in.
    pub fn uv(&self, tone: Tone) -> [f32; 2] {
        let slot = tone.slot() as f32 + 0.5;
        [slot / TEXTURE_WIDTH as f32, self.swatch_row_v()]
    }

    /// The v of the swatch row's centre.
    ///
    /// The frame contract carries uvs in the texture's own space with `v = 0` at
    /// the bottom edge: both consumers upload the PNG's top row first and flip
    /// `v` in their vertex shader. The swatch row is the image's first row, so
    /// its centre is half a pixel down from the top, which is `1 - 0.5 / height`
    /// in the contract's space. This is invisible while the texture is one pixel
    /// tall and turns every solid fill transparent once the legend atlas makes
    /// it a sheet - the bug that made the panel draw letters but neither the
    /// keycaps nor the cat.
    fn swatch_row_v(&self) -> f32 {
        1.0 - 0.5 / TEXTURE_HEIGHT as f32
    }

    /// The uv rect of a legend: `(u0, v0, du, dv)`, or `None` when the atlas has
    /// no glyph for `ch`.
    ///
    /// Same bottom-origin rule as [`Palette::swatch_row_v`]: the cell's top edge
    /// is `1 + row * GLYPH_H` rows down the image, so its uv is that distance
    /// from the bottom edge, and `dv` runs negative towards the bottom of the
    /// cell.
    pub fn glyph_cell(ch: char) -> Option<[f32; 4]> {
        let index = crate::glyphs::glyph_index(ch)? as u32;
        let col = index % GLYPH_COLS;
        let row = index / GLYPH_COLS;
        let width = TEXTURE_WIDTH as f32;
        let height = TEXTURE_HEIGHT as f32;
        let w = crate::glyphs::GLYPH_W as f32;
        let h = crate::glyphs::GLYPH_H as f32;
        let top = 1.0 - (1 + row * crate::glyphs::GLYPH_H) as f32 / height;
        Some([
            (col * crate::glyphs::GLYPH_W) as f32 / width,
            top,
            w / width,
            -h / height,
        ])
    }

    /// The uv rect of a badge label: `(u0, v0, du, dv)`, or `None` when the
    /// badge atlas has no cell for `ch`.
    ///
    /// The badge cells sit under the legend grid, in rows of three, and follow
    /// the same bottom-origin rule: `v0` is the cell's top edge, and `dv` runs
    /// negative towards the bottom of the cell.
    pub fn badge_cell(ch: char) -> Option<[f32; 4]> {
        let index = crate::glyphs::glyph_index(ch)? as u32;
        crate::badge_glyphs::coverage(ch)?;
        let col = index % crate::badge_glyphs::COLS;
        let row = index / crate::badge_glyphs::COLS;
        let cell = crate::badge_glyphs::CELL;
        let width = TEXTURE_WIDTH as f32;
        let height = TEXTURE_HEIGHT as f32;
        // Rows are counted from the top of the badge block, which itself starts
        // below the legend grid.
        let above = 1 + GLYPH_ROWS * crate::glyphs::GLYPH_H + row * cell;
        let top = 1.0 - above as f32 / height;
        Some([
            (col * cell) as f32 / width,
            top,
            cell as f32 / width,
            -(cell as f32) / height,
        ])
    }

    /// The uv rect of a printed legend: `(u0, v0, du, dv)`, or `None` when the
    /// legend atlas has no cell for `ch`.
    ///
    /// The legend cells sit under the badge block, in rows of twelve, and follow
    /// the same bottom-origin rule as everything else: `v0` is the cell's top
    /// edge, and `dv` runs negative towards the bottom of the cell.
    pub fn legend_cell(ch: char) -> Option<[f32; 4]> {
        crate::legend_glyphs::coverage(ch)?;
        let index = crate::legend_glyphs::index_of(ch)?;
        let col = index % crate::legend_glyphs::COLS;
        let row = index / crate::legend_glyphs::COLS;
        let cell = crate::legend_glyphs::CELL;
        let width = TEXTURE_WIDTH as f32;
        let height = TEXTURE_HEIGHT as f32;
        let above = 1
            + GLYPH_ROWS * crate::glyphs::GLYPH_H
            + BADGE_ROWS * crate::badge_glyphs::CELL
            + row * cell;
        let top = 1.0 - above as f32 / height;
        Some([
            (col * cell) as f32 / width,
            top,
            cell as f32 / width,
            -(cell as f32) / height,
        ])
    }

    /// The uv for a point at `t` down the body, where `t` runs 0 at the crown to 1
    /// at the seat.
    ///
    /// Only the Siamese coat has a body gradient - the others are a flat fill, and
    /// for them every `t` resolves to the same swatch.
    pub fn body_uv(&self, t: f32) -> [f32; 2] {
        if !matches!(self.appearance.coat, CoatTheme::Siamese) {
            return self.uv(Tone::Body);
        }
        let t = t.clamp(0.0, 1.0);
        let along = t * (RAMP_SLOTS - 1) as f32;
        let u = (SWATCH_SLOTS as f32 + 0.5 + along) / TEXTURE_WIDTH as f32;
        [u, self.swatch_row_v()]
    }

    /// The colour a tone resolves to, for the preview rasteriser and for tools.
    pub fn rgba(&self, tone: Tone) -> Rgba {
        self.swatches[tone.slot()]
    }

    /// Where to sample the sweep's light, `distance` of the way down its tail at
    /// this point on the hue wheel.
    ///
    /// Both arguments are fractions and neither is rounded: a hue of 0.5 lands
    /// between two columns and a distance between two rows, and the panel's
    /// filtering is what turns those into the gradient the reference painted.
    pub fn wash_uv(&self, hue: f32, distance: f32) -> [f32; 2] {
        let row = (distance / MARQUEE_REACH).clamp(0.0, 1.0) * (MARQUEE_ALPHA_ROWS - 1) as f32;
        [Self::hue_column(hue), table_v(MARQUEE_TOP as f32 + row)]
    }

    /// Where to sample how far the sweep has carried a keycap, at this point on
    /// the wheel.
    ///
    /// The two cap colours sit side by side in the table - the plain key first,
    /// the amber accent after it - because a cap is opaque and the two are never
    /// mixed in one fill.
    pub fn cap_uv(&self, hue: f32, carried: f32, amber: bool) -> [f32; 2] {
        let base = if amber { MARQUEE_HUES as f32 } else { 0.0 };
        let row = carried.clamp(0.0, 1.0) * (MARQUEE_CAP_ROWS - 1) as f32;
        [
            (base + Self::hue_column_scaled(hue) + 0.5) / TEXTURE_WIDTH as f32,
            table_v(CAP_TOP as f32 + row),
        ]
    }

    /// The two ends of the colour-point leg gradient, or `None` on a coat whose
    /// legs are not dipped.
    ///
    /// The reference fills a pointed leg with a gradient from the coat to its
    /// points; a flat swatch cannot, so the gradient is a column of the texture
    /// and the leg samples it by height - which is why a Siamese's paws fade
    /// into its legs instead of stopping at a hard line.
    pub fn sock_gradient(&self) -> Option<([f32; 2], [f32; 2])> {
        if !matches!(self.appearance.coat, CoatTheme::Siamese) {
            return None;
        }
        let u = 0.5 / TEXTURE_WIDTH as f32;
        Some((
            [u, table_v(SOCK_TOP as f32)],
            [u, table_v((SOCK_TOP + SOCK_ROWS - 1) as f32)],
        ))
    }

    fn hue_column(hue: f32) -> f32 {
        (Self::hue_column_scaled(hue) + 0.5) / TEXTURE_WIDTH as f32
    }

    /// A hue as a column count, without the half-texel that centres it: the call
    /// sites that need an offset add their own.
    fn hue_column_scaled(hue: f32) -> f32 {
        (hue.rem_euclid(1.0) * MARQUEE_HUES as f32).min(MARQUEE_HUES as f32 - 1.0)
    }

    /// The body colour at `t` down the silhouette, following the same ramp the
    /// texture does.
    pub fn body_rgba(&self, t: f32) -> Rgba {
        if !matches!(self.appearance.coat, CoatTheme::Siamese) {
            return self.rgba(Tone::Body);
        }
        let index = (t.clamp(0.0, 1.0) * (RAMP_SLOTS - 1) as f32).round() as usize;
        self.ramp[index.min(RAMP_SLOTS - 1)]
    }

    /// The swatch row and the legend atlas, as one RGBA image.
    pub fn pixels(&self) -> Vec<u8> {
        let width = TEXTURE_WIDTH as usize;
        let mut image = vec![0u8; width * TEXTURE_HEIGHT as usize * 4];

        let mut cursor = 0usize;
        let mut put = |image: &mut Vec<u8>, pixel: [u8; 4]| {
            image[cursor * 4..cursor * 4 + 4].copy_from_slice(&pixel);
            cursor += 1;
        };
        for tone in Tone::ALL {
            put(&mut image, self.swatches[tone.slot()].0);
        }
        for _ in TONE_COUNT..SWATCH_SLOTS {
            put(&mut image, [0, 0, 0, 0]);
        }
        for pixel in self.ramp {
            put(&mut image, pixel.0);
        }

        // Glyph bits are one byte per row, most significant column first, so the
        // leftmost pixel of a cell is the top bit.
        let ink = self.legend_ink().0;
        for (index, (_, rows)) in crate::glyphs::GLYPHS.iter().enumerate() {
            let col = index as u32 % GLYPH_COLS;
            let cell_row = index as u32 / GLYPH_COLS;
            for (gy, bits) in rows.iter().enumerate() {
                for gx in 0..crate::glyphs::GLYPH_W {
                    if bits >> (crate::glyphs::GLYPH_W - 1 - gx) & 1 == 0 {
                        continue;
                    }
                    let x = (col * crate::glyphs::GLYPH_W + gx) as usize;
                    let y = (1 + cell_row * crate::glyphs::GLYPH_H + gy as u32) as usize;
                    let at = (y * width + x) * 4;
                    image[at..at + 4].copy_from_slice(&ink);
                }
            }
        }
        // Badge cells carry eight bits of coverage rather than one. The ink is
        // premultiplied into the colour, which is what the panel's blend
        // expects: a half-covered texel contributes half the ink instead of a
        // dark pixel at half alpha, so the edge of a stroke fades rather than
        // haloes.
        let badge_top = 1 + GLYPH_ROWS * crate::glyphs::GLYPH_H;
        let size = crate::badge_glyphs::CELL;
        for (index, (character, _)) in crate::glyphs::GLYPHS.iter().enumerate() {
            let Some(cell) = crate::badge_glyphs::coverage(*character) else {
                continue;
            };
            let col = index as u32 % crate::badge_glyphs::COLS;
            let row = index as u32 / crate::badge_glyphs::COLS;
            blit_cell(
                &mut image,
                width,
                (col * size) as usize,
                (badge_top + row * size) as usize,
                size,
                cell,
                ink,
            );
        }
        // The printed legends, same eight bits and same premultiplication.
        let legend_top = badge_top + BADGE_ROWS * size;
        let legend_size = crate::legend_glyphs::CELL;
        for (index, character) in crate::legend_glyphs::CHARSET.iter().enumerate() {
            let Some(cell) = crate::legend_glyphs::coverage(*character) else {
                continue;
            };
            let col = index as u32 % crate::legend_glyphs::COLS;
            let row = index as u32 / crate::legend_glyphs::COLS;
            blit_cell(
                &mut image,
                width,
                (col * legend_size) as usize,
                (legend_top + row * legend_size) as usize,
                legend_size,
                cell,
                ink,
            );
        }

        // The marquee's two tables, at the bottom of the sheet. Both carry their
        // strength in their own colour - premultiplied, like the glyph cells
        // above - so that the panel's `(ONE, ONE_MINUS_SRC_ALPHA)` blend lays a
        // half-strength entry over the deck at half brightness instead of at
        // full brightness through a half-opaque hole.
        for row in 0..MARQUEE_ALPHA_ROWS {
            let distance = row as f32 / (MARQUEE_ALPHA_ROWS - 1) as f32 * MARQUEE_REACH;
            let alpha = MARQUEE_PEAK * (-distance / MARQUEE_FALLOFF).exp();
            let scale = alpha / 255.0;
            for column in 0..MARQUEE_HUES {
                let [r, g, b] = hsv(column as f32 / MARQUEE_HUES as f32, MARQUEE_SATURATION, 1.0);
                let at = ((MARQUEE_TOP + row) as usize * width + column as usize) * 4;
                image[at..at + 4].copy_from_slice(&[
                    (r * scale).round() as u8,
                    (g * scale).round() as u8,
                    (b * scale).round() as u8,
                    alpha.round() as u8,
                ]);
            }
        }
        // A cap is opaque, so its table stores the finished colour instead of an
        // alpha: the reference's own blend, twice - the head of the comet reads
        // white-hot, and the cap is then carried most of the way towards it.
        let bases = [
            self.keyboard_colour(Tone::KeyFill),
            self.keyboard_colour(Tone::Accent),
        ];
        for row in 0..MARQUEE_CAP_ROWS {
            let carried = row as f32 / (MARQUEE_CAP_ROWS - 1) as f32;
            for (block, base) in bases.iter().enumerate() {
                for column in 0..MARQUEE_HUES {
                    let [r, g, b] =
                        hsv(column as f32 / MARQUEE_HUES as f32, MARQUEE_SATURATION, 1.0);
                    let wheel = Rgba::rgb(r.round() as u8, g.round() as u8, b.round() as u8);
                    let lit = wheel.mix(WHITE, carried * carried * 0.5);
                    let fill = base.mix(lit, (carried * 0.88).min(0.9));
                    let at = ((CAP_TOP + row) as usize * width
                        + block * MARQUEE_HUES as usize
                        + column as usize)
                        * 4;
                    image[at..at + 4].copy_from_slice(&fill.0);
                }
            }
        }
        // The dip: cream held until a third of the way down so the leg reads as
        // the body it hangs from, then a smooth fall into the point colour. The
        // top of the column is transparent, because that is how the reference's
        // gradient starts - a leg that began at full opacity would show its own
        // outline against a body of nearly the same colour.
        for row in 0..SOCK_ROWS {
            let t = row as f32 / (SOCK_ROWS - 1) as f32;
            let cover = crate::physics::smoothstep(t / 0.25);
            let eased = crate::physics::smoothstep((t - 0.30) / 0.70);
            // The leg hangs from the bottom of the body, where the ramp has
            // already warmed to latte: starting the dip at cream would paint a
            // pale panel with an edge down each side of it.
            let colour = SIAMESE_LATTE.mix(SIAMESE_POINT, eased);
            let alpha = (cover * 255.0).round() as u8;
            let premultiplied = |channel: u8| (channel as f32 * cover).round() as u8;
            let at = ((SOCK_TOP + row) as usize * width) * 4;
            image[at..at + 4].copy_from_slice(&[
                premultiplied(colour.0[0]),
                premultiplied(colour.0[1]),
                premultiplied(colour.0[2]),
                alpha,
            ]);
        }
        image
    }

    /// The colour legends are printed in. The reference is explicit about this
    /// per theme: dark grey ink on the light caps, pale ink on the black ones.
    ///
    /// The reference draws them at `Color(198, ...)` - three quarters opaque -
    /// which reads as soft print on a desktop window where a legend is forty
    /// pixels tall. A legend here is seven pixels tall on the panel and one
    /// stroke wide, so that 0.78 does not soften anything: it puts a floor under
    /// the ink. A fully covered pixel of `36` at 0.78 over a `247` cap lands at
    /// 82, and every stroke has partially covered pixels either side of it, so
    /// the whole legend sat in a 82..150 band and read as grey haze rather than
    /// as text. Measured on the device: not one pixel of `SPACE` came out below
    /// 70. Solid ink is what makes a single stroke survive the panel's filtering.
    fn legend_ink(&self) -> Rgba {
        match self.appearance.keyboard {
            // The reference prints the same dark grey on the milk and the cream
            // board, and only flips to pale ink on the black one, where a dark
            // print would disappear.
            KeyboardTheme::ClassicMilk | KeyboardTheme::RetroCream => Rgba::rgb(36, 36, 41),
            KeyboardTheme::MidnightHacker => Rgba::rgb(224, 230, 235),
        }
    }

    fn sample_ramp(&mut self) {
        // The reference paints the Siamese body with four stops: cream, cream
        // again just below the chin, then latte, latte at the seat.
        const STOPS: [(f32, Rgba); 4] = [
            (0.0, SIAMESE_CREAM),
            (0.22, SIAMESE_CREAM),
            (0.80, SIAMESE_LATTE),
            (1.0, SIAMESE_LATTE),
        ];
        for (index, pixel) in self.ramp.iter_mut().enumerate() {
            let t = index as f32 / (RAMP_SLOTS - 1) as f32;
            *pixel = sample_stops(&STOPS, t);
        }
    }

    fn tone_colour(&self, tone: Tone) -> Rgba {
        let coat = self.appearance.coat;
        match tone {
            Tone::Body => match coat {
                CoatTheme::ClassicBlack => CAT_BLACK,
                CoatTheme::Siamese => SIAMESE_CREAM,
                CoatTheme::Shorthair => Rgba::rgb(0xC2, 0xC5, 0xC1),
                CoatTheme::OrangeWhite => PAPER_WHITE,
            },
            Tone::Paw => {
                if coat.patterned() {
                    PAPER_WHITE
                } else if matches!(coat, CoatTheme::Siamese) {
                    SIAMESE_POINT
                } else {
                    CAT_BLACK
                }
            }
            Tone::EarTail => match coat {
                CoatTheme::Siamese => SIAMESE_POINT,
                CoatTheme::OrangeWhite => Rgba::rgb(0xD8, 0xAA, 0x73),
                _ => self.tone_colour(Tone::Body),
            },
            Tone::Crease => {
                if coat.patterned() {
                    Rgba::rgb(0x8B, 0x81, 0x71).fade(0.60)
                } else if matches!(coat, CoatTheme::Siamese) {
                    // Mint on cream reads as a scratch. The reference separates
                    // the Siamese's legs with the same brown it outlines the
                    // coat with, softened.
                    SIAMESE_OUTLINE.fade(0.72)
                } else {
                    CONTOUR_MINT
                }
            }
            Tone::Outline => match coat {
                CoatTheme::Siamese => SIAMESE_OUTLINE,
                _ => Rgba::translucent(0, 0, 0, 0),
            },
            Tone::Whisker => match coat {
                CoatTheme::Siamese => SIAMESE_WHISKER,
                _ => WHISKER_WHITE,
            },
            Tone::Iris => self.eye_colour(),
            Tone::Pupil => CAT_BLACK,
            Tone::Sparkle => Rgba::rgb(255, 255, 255),
            Tone::Shadow => Rgba::translucent(0, 0, 0, 60),
            Tone::DeckBase
            | Tone::DeckTop
            | Tone::KeyFill
            | Tone::KeyBorder
            | Tone::Accent
            | Tone::KeyGlowSoft
            | Tone::KeyGlowMid
            | Tone::KeyGlowStrong => self.keyboard_colour(tone),
            Tone::GlowHaloFar => self.eye_colour().fade(0.13),
            Tone::GlowHaloMid => self.eye_colour().fade(0.20),
            Tone::GlowHaloNear => self.eye_colour().fade(0.28),
            Tone::HindRim => self.tone_colour(Tone::Crease).fade(0.58),
            Tone::BadgeFace => Rgba::rgb(249, 248, 243),
            // Straight from the reference's mark table, coat by coat; the alpha
            // is the table's own and does not move with the theme.
            //
            // Stored straight, like every other translucent tone here, and for
            // the same reason: the palette row has always carried straight alpha
            // and been read that way. The panel blends premultiplied, so a
            // translucent swatch lands a touch brighter than the reference's own
            // blend - a stripe of `36` at three quarters over silver fur comes
            // out at about 102 instead of 89. Correcting that means
            // premultiplying the whole swatch row at once, creases included,
            // which is a change to every coat rather than to this one.
            Tone::CoatStripeSoft => Rgba::translucent(0x36, 0x35, 0x36, 191),
            Tone::CoatStripeStrong => Rgba::translucent(0x36, 0x35, 0x36, 219),
            Tone::CoatPatch => Rgba::rgb(0xF2, 0xEE, 0xE4),
            Tone::CoatCap => Rgba::rgb(0xD8, 0xAA, 0x73),
            Tone::CoatBrow => Rgba::translucent(0xA5, 0x75, 0x43, 122),
            // The Siamese's face, from its own skin entry. Fixed rather than
            // themed: the reference gives these two a literal colour and lets
            // the coat keep it.
            Tone::Nose => Rgba::translucent(36, 23, 20, 242),
            Tone::MouthLine => Rgba::translucent(199, 168, 143, 140),
            // The yawn, colour for colour out of `drawYawnMouth`. The alphas the
            // reference computes per frame (tongue opacity and fang scale ramp
            // with how wide the mouth is) are baked at full width here: the
            // painter scales them by the same ramp, and a swatch cannot.
            Tone::YawnInner => Rgba::translucent(194, 46, 61, 250),
            Tone::YawnShadow => Rgba::translucent(122, 20, 36, 153),
            Tone::YawnDeep => Rgba::translucent(92, 13, 26, 102),
            Tone::Tongue => Rgba::translucent(245, 122, 143, 242),
            Tone::TongueTip => Rgba::translucent(255, 184, 199, 122),
            Tone::TongueGroove => Rgba::translucent(194, 58, 80, 122),
            Tone::Fang => Rgba::translucent(255, 252, 245, 250),
            // The rim darkens on a dark coat so the mouth still reads as a hole
            // rather than as a pale patch; the painter picks between the two.
            Tone::YawnRimDark => Rgba::translucent(107, 20, 31, 216),
            Tone::YawnRimLight => Rgba::translucent(143, 56, 66, 184),
        }
    }

    fn eye_colour(&self) -> Rgba {
        match self.appearance.eyes {
            EyeTheme::NeonChartreuse => Rgba::rgb(201, 242, 64),
            EyeTheme::SiameseBlue => Rgba::rgb(94, 199, 250),
            EyeTheme::WarmAmber => Rgba::rgb(250, 194, 56),
            EyeTheme::IceCyan => Rgba::rgb(115, 235, 245),
            EyeTheme::ReferenceHazel => Rgba::rgb(218, 178, 87),
            EyeTheme::SoftAmber => Rgba::rgb(217, 173, 85),
        }
    }

    fn keyboard_colour(&self, tone: Tone) -> Rgba {
        let (deck_base, deck_top, key_fill, key_border, accent) = match self.appearance.keyboard {
            KeyboardTheme::ClassicMilk => (
                Rgba::rgb(26, 26, 31),
                Rgba::rgb(36, 36, 41),
                Rgba::rgb(247, 246, 240),
                Rgba::translucent(199, 196, 189, 190),
                Rgba::rgb(247, 179, 41),
            ),
            KeyboardTheme::MidnightHacker => (
                Rgba::rgb(15, 15, 20),
                Rgba::rgb(26, 28, 33),
                Rgba::rgb(54, 56, 64),
                Rgba::translucent(28, 28, 33, 242),
                Rgba::rgb(196, 240, 64),
            ),
            KeyboardTheme::RetroCream => (
                Rgba::rgb(64, 61, 56),
                Rgba::rgb(97, 92, 84),
                Rgba::rgb(230, 224, 209),
                Rgba::translucent(173, 166, 153, 216),
                Rgba::rgb(224, 107, 61),
            ),
        };
        match tone {
            Tone::DeckBase => deck_base,
            Tone::DeckTop => deck_top,
            Tone::KeyFill => key_fill,
            Tone::KeyBorder => key_border,
            Tone::KeyGlowSoft => key_fill.mix(self.eye_colour(), 0.30),
            Tone::KeyGlowMid => key_fill.mix(self.eye_colour(), 0.58),
            Tone::KeyGlowStrong => key_fill.mix(self.eye_colour(), 0.86),
            _ => accent,
        }
    }
}

/// White, for the hot head of the sweep's comet.
const WHITE: Rgba = Rgba::rgb(255, 255, 255);

/// The v of a row counted down from the top of the sheet, allowed to be
/// fractional so filtering interpolates between two rows.
///
/// Same bottom-origin rule as [`Palette::swatch_row_v`]: the panel flips `v` in
/// its shader, so a row's centre is `1 - (row + 0.5) / height`.
fn table_v(row: f32) -> f32 {
    1.0 - (row + 0.5) / TEXTURE_HEIGHT as f32
}

/// One point on the sweep's colour wheel, as the reference computes it.
///
/// Straight from `hsvColor`: hue in turns, a chroma and a second channel, and
/// the sixth of the wheel decides which of them lands in which channel.
fn hsv(hue: f32, saturation: f32, value: f32) -> [f32; 3] {
    let hue = hue.rem_euclid(1.0) * 6.0;
    let chroma = value * saturation;
    let second = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
    let base = value - chroma;
    let (r, g, b) = match hue as u32 % 6 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    [(r + base) * 255.0, (g + base) * 255.0, (b + base) * 255.0]
}

/// Copies one cell's coverage into the sheet, premultiplying the ink.
///
/// The cells above the legend atlas are hand-drawn one-bit grids whose ink is
/// written a pixel at a time; these carry a byte of coverage per texel instead,
/// and a half-covered texel has to contribute half the ink rather than a dark
/// pixel at half alpha. The panel blends with `(ONE, ONE_MINUS_SRC_ALPHA)`, so
/// the ink is multiplied in here and left straight in the texture.
fn blit_cell(
    image: &mut [u8],
    width: usize,
    left: usize,
    top: usize,
    side: u32,
    cell: &[u8],
    ink: [u8; 4],
) {
    let fade = |channel: u8, coverage: u8| (channel as u32 * coverage as u32 / 255) as u8;
    for gy in 0..side {
        for gx in 0..side {
            let coverage = cell[(gy * side + gx) as usize];
            if coverage == 0 {
                continue;
            }
            let at = ((top + gy as usize) * width + left + gx as usize) * 4;
            image[at..at + 4].copy_from_slice(&[
                fade(ink[0], coverage),
                fade(ink[1], coverage),
                fade(ink[2], coverage),
                coverage,
            ]);
        }
    }
}

fn sample_stops(stops: &[(f32, Rgba)], t: f32) -> Rgba {
    for window in stops.windows(2) {
        let (from_at, from) = window[0];
        let (to_at, to) = window[1];
        if t <= to_at {
            let span = (to_at - from_at).max(f32::EPSILON);
            return from.mix(to, ((t - from_at) / span).clamp(0.0, 1.0));
        }
    }
    stops[stops.len() - 1].1
}

/// Maps a canvas point into the model space the render contract speaks: the
/// canvas is `pixels_per_unit` pixels to one unit, and `y` points up.
pub const PIXELS_PER_UNIT: f32 = 160.0;
pub const CANVAS_WIDTH: f32 = 360.0;

/// The area the reference actually draws in: its own window, 360 by 320.
///
/// Everything the painter emits lives inside this. It is not the same thing as
/// the canvas the frame is framed against - see [`CANVAS_HEIGHT`].
pub const DRAWING_HEIGHT: f32 = 320.0;

/// The canvas the frame is framed against, which is square on purpose.
///
/// A background image is drawn by the panel across the canvas rectangle, so a
/// 9:8 canvas would letterbox the picture into a band with black above and
/// below it - on a round panel that is a strip floating in a black circle. The
/// canvas carries twenty pixels of margin above and below the drawing area
/// instead, which makes the rectangle square and lets a background fill the
/// whole panel.
///
/// Nothing about the cat moves: the painter still works in the drawing area's
/// coordinates, and the margin only widens the rectangle the panel frames. In
/// model units the picture stays exactly where it was, at the same scale.
pub const CANVAS_HEIGHT: f32 = 360.0;

/// Canvas-space `y` of the top of the drawing area, i.e. how far the canvas
/// reaches above it.
pub const CANVAS_TOP: f32 = -20.0;

pub fn to_model(point: geom::Pt) -> [f32; 2] {
    [point.x / PIXELS_PER_UNIT, -point.y / PIXELS_PER_UNIT]
}
