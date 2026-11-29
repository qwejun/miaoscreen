//! Temporary diagnostic: print one rest frame's parts, and the atlas texel each
//! part's first vertex would sample.
//!
//! The panel was drawing the keyboard legends but neither the keycaps nor the
//! cat. Both of those are solid fills that sample the swatch row, and legends
//! sample the glyph grid, so the two halves of the atlas can be compared
//! directly: a solid part whose sampled texel is transparent is a part the panel
//! skips for the wrong reason.

// The workspace denies console output so the app cannot log with `println!`;
// this example is a command-line tool whose output is the whole point.
#![allow(clippy::print_stdout)]

use bongocat_kurocat::palette::{TEXTURE_HEIGHT, TEXTURE_WIDTH};
use bongocat_kurocat::{Appearance, CatView, Palette, painter_parts};

fn main() {
    let palette = Palette::new(Appearance::default());
    let parts = painter_parts(&palette, &CatView::rest());
    let bytes = palette.pixels();
    let at = |u: f32, v: f32| -> [u8; 4] {
        let x = ((u * TEXTURE_WIDTH as f32) as i32).clamp(0, TEXTURE_WIDTH as i32 - 1) as usize;
        // The contract's v runs from the bottom edge; the image's rows run from
        // the top. Sample the row the panel would actually read.
        let y = (((1.0 - v) * TEXTURE_HEIGHT as f32) as i32).clamp(0, TEXTURE_HEIGHT as i32 - 1)
            as usize;
        let i = (y * TEXTURE_WIDTH as usize + x) * 4;
        [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]
    };

    println!(
        "appearance={:?} parts={} atlas={}x{}",
        palette.appearance(),
        parts.len(),
        TEXTURE_WIDTH,
        TEXTURE_HEIGHT
    );
    for (index, part) in parts.iter().enumerate() {
        let mut min = (f32::MAX, f32::MAX);
        let mut max = (f32::MIN, f32::MIN);
        for point in &part.outline {
            min = (min.0.min(point.x), min.1.min(point.y));
            max = (max.0.max(point.x), max.1.max(point.y));
        }
        let (kind, uv) = match part.uv.first() {
            Some(uv) => ("legend", *uv),
            None => ("solid", palette.uv(part.tone)),
        };
        let texel = at(uv[0], uv[1]);
        println!(
            "{index:>2} {kind:>6} tone={:<14} opacity={:.2} verts={:>3} tris={:>3} \
             bbox=({:.0},{:.0})-({:.0},{:.0}) uv=({:.4},{:.4}) texel={:?}",
            format!("{:?}", part.tone),
            part.opacity,
            part.outline.len(),
            part.indices.len(),
            min.0,
            min.1,
            max.0,
            max.1,
            uv[0],
            uv[1],
            texel
        );
    }
}
