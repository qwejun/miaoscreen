//! Offline preview: rasterise the cat's polygons to a PNG.
//!
//! The panel does the real rasterising, on a device this build cannot reach from
//! a test. This example does the same job in software, so a pose can be looked at
//! on a laptop before it is pushed to a round screen: same parts, same palette,
//! same draw order, one pixel at a time.
//!
//! `cargo run -p bongocat-kurocat --example preview -- <out.png> [picture|none] [coat]`
//!
//! The coat is `black` (the default), `siamese`, `shorthair` or `orange`: the two
//! tabbies are the only way to look at the coat marks without a device.

// The workspace denies console output so the app cannot log with `println!`;
// this example is a command-line tool whose progress is meant for the terminal.
#![allow(clippy::print_stderr)]

use bongocat_kurocat::{
    Appearance, CoatTheme, EyeTheme, KeyboardTheme, Motion, Palette, Part, PhysicalKey,
    painter_parts_live,
};

/// The palette image: one swatch row on top of the legend atlas.
struct Atlas {
    width: u32,
    height: u32,
    pixels: Vec<[u8; 4]>,
}

impl Atlas {
    fn new(palette: &Palette) -> Self {
        let bytes = palette.pixels();
        Self {
            width: bongocat_kurocat::palette::TEXTURE_WIDTH,
            height: bongocat_kurocat::palette::TEXTURE_HEIGHT,
            pixels: bytes
                .chunks_exact(4)
                .map(|p| [p[0], p[1], p[2], p[3]])
                .collect(),
        }
    }

    /// Bilinear, at the texel centres, because the panel filters and a
    /// point-sampled preview would show steps the device does not have - which
    /// is exactly the thing a preview is for checking.
    ///
    /// `v` arrives bottom-origin, the way the frame contract carries it and the
    /// way the panel's shader flips it back before sampling; the sheet is stored
    /// top row first, so the row is counted from the other end here too.
    fn at(&self, u: f32, v: f32) -> [u8; 4] {
        let x = u * self.width as f32 - 0.5;
        let y = (1.0 - v) * self.height as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let texel = |x: i32, y: i32| {
            let x = x.clamp(0, self.width as i32 - 1) as usize;
            let y = y.clamp(0, self.height as i32 - 1) as usize;
            self.pixels[y * self.width as usize + x]
        };
        let (x0, y0) = (x0 as i32, y0 as i32);
        let corners = [
            texel(x0, y0),
            texel(x0 + 1, y0),
            texel(x0, y0 + 1),
            texel(x0 + 1, y0 + 1),
        ];
        let mut out = [0u8; 4];
        for channel in 0..4 {
            let top = corners[0][channel] as f32 * (1.0 - fx) + corners[1][channel] as f32 * fx;
            let bottom = corners[2][channel] as f32 * (1.0 - fx) + corners[3][channel] as f32 * fx;
            out[channel] = (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
        }
        out
    }
}

/// Canvas size in canvas pixels, matching `palette::CANVAS_*`.
///
/// The canvas is square and the drawing area is not, so everything the painter
/// emits is shifted down by the margin before it lands on the canvas - which is
/// what the panel does with the same rectangle.
const W: u32 = bongocat_kurocat::palette::CANVAS_WIDTH as u32;
const H: u32 = bongocat_kurocat::palette::CANVAS_HEIGHT as u32;
const OFFSET_Y: f32 = -bongocat_kurocat::palette::CANVAS_TOP;
/// Supersampling factor. The panel draws at a larger size than the canvas, so a
/// preview with hard aliased edges would misrepresent what a keycap looks like.
const SS: u32 = 3;

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "kurocat-preview.png".to_string());
    // `preview <out.png> [picture]`. The picture goes through the same fitting
    // the product uses, so what this sheet shows is what the panel will get.
    // `preview <out.png> [picture] [coat]`. The coat is which of the four the
    // sheet is drawn with; the two patterned ones are the only way to see the
    // stripes without a device, and they are what the marks are checked against.
    let coat = match std::env::args().nth(3).as_deref() {
        None | Some("black") => CoatTheme::ClassicBlack,
        Some("siamese") => CoatTheme::Siamese,
        Some("shorthair") => CoatTheme::Shorthair,
        Some("orange") => CoatTheme::OrangeWhite,
        Some(other) => panic!("unknown coat {other}"),
    };
    let backdrop = std::env::args()
        .nth(2)
        .filter(|source| !source.is_empty() && source != "none")
        .map(|source| {
            let fitted = std::env::temp_dir().join(format!(
                "bongocat-kurocat-preview-background-{}.png",
                std::process::id()
            ));
            let (width, height) =
                bongocat_kurocat::write_background_png(std::path::Path::new(&source), &fitted)
                    .expect("the background fits");
            eprintln!("background: {source} -> {width}x{height}");
            image::open(&fitted)
                .expect("the fitted background reads back")
                .to_rgba8()
        });

    // Six poses, filling the two-by-three sheet. The edges are what is worth
    // checking - a paw that overshoots the keyboard shows up there first - and
    // the last two are the only way to see the yawn and the sleep "z" without
    // waiting a minute and a half per run.
    let panels: [(&str, Vec<PhysicalKey>); 6] = [
        ("rest", vec![]),
        ("A", vec![PhysicalKey::A]),
        ("K0", vec![PhysicalKey::K0]),
        (
            "multi",
            vec![
                PhysicalKey::G,
                PhysicalKey::H,
                PhysicalKey::J,
                PhysicalKey::K,
            ],
        ),
        ("yawn", vec![]),
        ("asleep", vec![]),
    ];

    let cols = 3u32;
    let sheet_w = W * cols;
    let sheet_h = H * 2;
    let mut sheet = vec![[0u8, 0, 0, 0]; (sheet_w * sheet_h) as usize];

    // `preview <out.png> [picture] [coat] [texture.png]`: the sheet the panel
    // uploads, which is the only way to look at the tables baked into its bottom
    // rows - the sweep's colours, and nothing else, live down there.
    if let Some(path) = std::env::args().nth(4) {
        let appearance = Appearance {
            coat,
            keyboard: KeyboardTheme::ClassicMilk,
            eyes: EyeTheme::NeonChartreuse,
        };
        let palette = Palette::new(appearance);
        bongocat_kurocat::write_palette_png(&palette, std::path::Path::new(&path))
            .expect("the texture writes");
        eprintln!("texture: {path}");
    }

    for (index, (label, keys)) in panels.iter().enumerate() {
        let appearance = Appearance {
            coat,
            keyboard: KeyboardTheme::ClassicMilk,
            eyes: EyeTheme::NeonChartreuse,
        };
        let palette = Palette::new(appearance);

        let mut motion = Motion::new();
        for key in keys {
            motion.key_down(*key);
        }
        let mut view = motion.update(0.0);
        if *label == "yawn" {
            // Forty-two seconds of quiet before the jaw starts opening, and a
            // second of hold after that; stop on the frame where it is widest.
            let mut caught = false;
            for _ in 0..3600 {
                view = motion.update(1.0 / 60.0);
                if view.yawn > 0.98 {
                    caught = true;
                    break;
                }
            }
            assert!(caught, "the cat never yawned");
        } else if *label == "asleep" {
            // Sleep starts at 45 seconds of quiet and ramps over another 35, and
            // each "z" lives 0.9s out of a 2.6s cycle - so a fixed frame count
            // lands in the gap more often than not. Wait for the cat to be fully
            // asleep first, then take the frame where a fresh "z" has just
            // risen off the head.
            let mut settled = false;
            for _ in 0..7200 {
                view = motion.update(1.0 / 60.0);
                if motion.sleepiness() > 0.97 {
                    settled = true;
                    break;
                }
            }
            assert!(settled, "the cat never fell asleep");
            // A "z" has to be *fresh*: the loop above can stop with one already
            // three quarters of the way through its 0.9s life, and advancing
            // from there lands on the frame where it expires.
            let mut posed = false;
            for _ in 0..600 {
                view = motion.update(1.0 / 60.0);
                if motion.sparkles().iter().any(|z| z.age < 0.05) {
                    // Ten frames of rise: enough to clear the ear, not enough to
                    // have faded.
                    for _ in 0..10 {
                        view = motion.update(1.0 / 60.0);
                    }
                    posed = true;
                    break;
                }
            }
            assert!(posed, "no sleep z ever appeared");
        } else {
            // Let the springs settle the way a held key would: the paw has to
            // travel before the frame is representative.
            for _ in 0..75 {
                view = motion.update(1.0 / 60.0);
            }
            // A badge lives 1.25s, so the settling above outlives it. Re-press to
            // put one in the air and advance only far enough for the pop-in to
            // finish, which is the frame where the badge is worth looking at.
            for key in keys {
                motion.key_up(*key);
                motion.key_down(*key);
            }
            for _ in 0..10 {
                view = motion.update(1.0 / 60.0);
            }
        }

        let parts = painter_parts_live(
            &palette,
            &view,
            motion.press(),
            motion.badges(),
            motion.sparkles(),
        );
        let atlas = Atlas::new(&palette);
        let frame = raster(&palette, &atlas, &parts);

        let ox = (index as u32 % cols) * W;
        let oy = (index as u32 / cols) * H;
        for y in 0..H {
            for x in 0..W {
                let slot = ((oy + y) * sheet_w + ox + x) as usize;
                // The cat's own pixels decide where they are opaque; wherever
                // they are not, the backdrop shows through.
                sheet[slot] = match &backdrop {
                    Some(picture) => over(
                        frame[(y * W + x) as usize],
                        premultiplied(picture.get_pixel(x, y).0),
                    ),
                    None => frame[(y * W + x) as usize],
                };
            }
        }
        eprintln!(
            "panel {index}: {label} ({} parts, eye_open {:.2}, sleepiness {:.2}, sweep {:.2}, {} z)",
            parts.len(),
            view.eye_open,
            motion.sleepiness(),
            view.marquee_phase,
            motion.sparkles().len()
        );
    }

    let image = image::RgbaImage::from_raw(sheet_w, sheet_h, sheet.concat())
        .expect("sheet matches its declared size");
    // The canvas has been premultiplied all the way down; a PNG is not.
    let image = image::RgbaImage::from_fn(sheet_w, sheet_h, |x, y| {
        let pixel = image.get_pixel(x, y).0;
        image::Rgba(straight_alpha(pixel))
    });
    image.save(&out).expect("writing the preview");
    eprintln!("wrote {out} ({sheet_w}x{sheet_h})");
}

/// Rasterises every part, in order, into a transparent canvas.
fn raster(palette: &Palette, atlas: &Atlas, parts: &[Part]) -> Vec<[u8; 4]> {
    let bw = W * SS;
    let bh = H * SS;
    let mut big = vec![[0u8, 0, 0, 0]; (bw * bh) as usize];

    for part in parts {
        let flat = palette.rgba(part.tone).0;
        for triangle in &part.indices {
            let a = triangle[0] as usize;
            let mut b = triangle[1] as usize;
            let mut c = triangle[2] as usize;

            // The painter works in the drawing area; the canvas carries a
            // margin above it, so everything moves down by that much.
            let x0 = part.outline[a].x * SS as f32;
            let y0 = (part.outline[a].y + OFFSET_Y) * SS as f32;
            let mut x1 = part.outline[b].x * SS as f32;
            let mut y1 = (part.outline[b].y + OFFSET_Y) * SS as f32;
            let mut x2 = part.outline[c].x * SS as f32;
            let mut y2 = (part.outline[c].y + OFFSET_Y) * SS as f32;

            let mut denom = (y1 - y2) * (x0 - x2) + (x2 - x1) * (y0 - y2);
            if denom.abs() < 1e-6 {
                continue;
            }
            // A negative denominator just means the winding is the other way;
            // flipping two corners makes the barycentrics come out positive.
            if denom < 0.0 {
                std::mem::swap(&mut b, &mut c);
                std::mem::swap(&mut x1, &mut x2);
                std::mem::swap(&mut y1, &mut y2);
                denom = -denom;
            }

            let min_x = x0.min(x1).min(x2).floor().max(0.0) as i64;
            let max_x = (x0.max(x1).max(x2).ceil() as i64).min(bw as i64 - 1);
            let min_y = y0.min(y1).min(y2).floor().max(0.0) as i64;
            let max_y = (y0.max(y1).max(y2).ceil() as i64).min(bh as i64 - 1);

            let ramp = |i: usize| part.ramp_t.get(i).copied();
            let uv = |i: usize| part.uv.get(i).copied();

            for py in min_y..=max_y {
                let cy = py as f32 + 0.5;
                for px in min_x..=max_x {
                    let cx = px as f32 + 0.5;
                    let w0 = ((y1 - y2) * (cx - x2) + (x2 - x1) * (cy - y2)) / denom;
                    let w1 = ((y2 - y0) * (cx - x2) + (x0 - x2) * (cy - y2)) / denom;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let mut colour = match (uv(a), uv(b), uv(c)) {
                        (Some(u0), Some(u1), Some(u2)) => {
                            let su = w0 * u0[0] + w1 * u1[0] + w2 * u2[0];
                            let sv = w0 * u0[1] + w1 * u1[1] + w2 * u2[1];
                            atlas.at(su, sv)
                        }
                        _ => match (ramp(a), ramp(b), ramp(c)) {
                            (Some(t0), Some(t1), Some(t2)) => {
                                palette.body_rgba(w0 * t0 + w1 * t1 + w2 * t2).0
                            }
                            _ => flat,
                        },
                    };
                    // A part that is fading carries its alpha here; the panel
                    // applies the same multiplier to the whole sample.
                    if part.opacity < 1.0 {
                        for channel in colour.iter_mut() {
                            *channel = (*channel as f32 * part.opacity) as u8;
                        }
                    }
                    let slot = (py as u32 * bw + px as u32) as usize;
                    big[slot] = over(colour, big[slot]);
                }
            }
        }
    }

    // Box-filter down to canvas size.
    let mut out = vec![[0u8, 0, 0, 0]; (W * H) as usize];
    let n = SS * SS;
    for y in 0..H {
        for x in 0..W {
            let mut sum = [0u32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let p = big[(((y * SS + sy) * bw) + (x * SS + sx)) as usize];
                    for (channel, value) in p.iter().enumerate() {
                        sum[channel] += *value as u32;
                    }
                }
            }
            out[(y * W + x) as usize] = [
                (sum[0] / n) as u8,
                (sum[1] / n) as u8,
                (sum[2] / n) as u8,
                (sum[3] / n) as u8,
            ];
        }
    }
    out
}

/// Source-over compositing the way the panel does it.
///
/// Both sides are premultiplied: the panel's blend is
/// `(ONE, ONE_MINUS_SRC_ALPHA)`, so whatever a texel stores is added as it
/// stands and only the destination is scaled back. A table baked with its own
/// strength in its colour - the sweep's gradients, the glyph coverage - then
/// lands at that strength instead of being multiplied down twice.
///
/// The one consequence worth knowing: a swatch that stores straight alpha is
/// laid down slightly brighter here than the reference's own blend would put it,
/// because that is exactly what the panel does with it.
fn over(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let a = src[3] as u32;
    if a == 255 {
        return src;
    }
    if a == 0 {
        return dst;
    }
    let inv = 255 - a;
    // Saturating rather than wrapping: `as u8` would roll a channel that ran past
    // 255 back to a dark value, and the panel's framebuffer clamps.
    let add = |under: u8, above: u8| (above as u32 + under as u32 * inv / 255).min(255) as u8;
    [
        add(dst[0], src[0]),
        add(dst[1], src[1]),
        add(dst[2], src[2]),
        (a + dst[3] as u32 * inv / 255).min(255) as u8,
    ]
}

/// Premultiplies a straight-alpha pixel, for the backdrop the product loads from
/// a PNG: everything else here is already in the panel's convention.
fn premultiplied(pixel: [u8; 4]) -> [u8; 4] {
    let a = pixel[3] as u32;
    [
        (pixel[0] as u32 * a / 255) as u8,
        (pixel[1] as u32 * a / 255) as u8,
        (pixel[2] as u32 * a / 255) as u8,
        pixel[3],
    ]
}

/// The inverse, applied once at the end: a PNG carries straight alpha, and
/// saving the premultiplied canvas as it stands would darken every soft edge.
fn straight_alpha(pixel: [u8; 4]) -> [u8; 4] {
    let a = pixel[3] as u32;
    if a == 255 {
        return pixel;
    }
    // A fringe this faint is invisible on the panel, and dividing by its own
    // alpha turns whatever rounding was left into a saturated colour: a
    // four-percent edge of the sweep reads as a hot magenta spike once a viewer
    // drops the alpha channel. There is nothing there to keep.
    if a < 8 {
        return [0, 0, 0, 0];
    }
    [
        (pixel[0] as u32 * 255 / a).min(255) as u8,
        (pixel[1] as u32 * 255 / a).min(255) as u8,
        (pixel[2] as u32 * 255 / a).min(255) as u8,
        pixel[3],
    ]
}
