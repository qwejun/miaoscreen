//! Turning the painted polygons into the frame the rest of the product speaks.
//!
//! This is the whole reason the cat can live next to a Live2D model without a
//! second renderer on either end: the contract already carries arbitrary
//! `vertices + indices + texture_id`, and the panel rasterises that itself. A
//! procedural cat is therefore just a model whose drawables happen to come from
//! arithmetic instead of a Cubism mesh - no protocol change, no backend change,
//! and the same validation.

use std::path::{Path, PathBuf};

use bongocat_render::{
    BackgroundAsset, BlendMode, CanvasInfo, DrawableDynamicFlags, DrawableId, DrawableSnapshot,
    ModelBounds, RenderResources, RenderSnapshot, TextureAsset, TextureId, Vertex,
};

use crate::painter::Part;
use crate::palette::{CANVAS_HEIGHT, CANVAS_TOP, CANVAS_WIDTH, PIXELS_PER_UNIT, Palette, to_model};

/// The one texture this model loads: the swatch row.
pub const PALETTE_TEXTURE: &str = "kurocat-palette.png";

/// The longest edge a background is resized to.
///
/// The panel is a few hundred pixels across and the picture travels as a PNG
/// over the link, so a 12-megapixel photo is two orders of magnitude more data
/// than any of it can show. 512 is the largest the round panel can use even
/// after scaling up.
const BACKGROUND_EDGE: u32 = 512;

pub fn canvas() -> CanvasInfo {
    CanvasInfo {
        width: CANVAS_WIDTH,
        height: CANVAS_HEIGHT,
        origin_x: 0.0,
        // `ModelBounds::from_canvas` reads this as the canvas's own origin, so
        // this is what puts the drawing area in the middle of a square.
        origin_y: -CANVAS_TOP,
        pixels_per_unit: PIXELS_PER_UNIT,
    }
}

pub fn bounds() -> ModelBounds {
    ModelBounds::from_canvas(canvas())
}

/// Builds one frame from the painted parts, in draw order.
pub fn snapshot(palette: &Palette, parts: &[Part], texture_id: TextureId) -> RenderSnapshot {
    let drawables = parts
        .iter()
        .enumerate()
        .map(|(order, part)| drawable(palette, part, order, texture_id))
        .collect();

    RenderSnapshot {
        canvas: canvas(),
        bounds: bounds(),
        active_keys: Vec::new(),
        model_opacity: 1.0,
        mirror_horizontal: false,
        drawables,
    }
}

fn drawable(
    palette: &Palette,
    part: &Part,
    order: usize,
    texture_id: TextureId,
) -> DrawableSnapshot {
    let vertices = part
        .outline
        .iter()
        .enumerate()
        .map(|(index, point)| Vertex {
            position: to_model(*point),
            // An explicit uv wins: that is how a legend names its glyph cell.
            // Otherwise the vertex samples a swatch, or a point on the body ramp.
            uv: match part.uv.get(index) {
                Some(uv) => *uv,
                None => match part.ramp_t.get(index) {
                    Some(t) => palette.body_uv(*t),
                    None => palette.uv(part.tone),
                },
            },
        })
        .collect();

    DrawableSnapshot {
        id: DrawableId::new(order),
        dynamic_flags: DrawableDynamicFlags::default(),
        render_order: order as i32,
        visible: true,
        texture_id,
        opacity: part.opacity,
        // The outline the painter produced is already normalised to positive
        // winding, but a shape wound the other way on one axis reads the same at
        // this size, and a two-sided drawable cannot be wrong about it.
        blend_mode: BlendMode::Normal,
        double_sided: true,
        inverted_mask: false,
        multiply_color: [1.0, 1.0, 1.0, 1.0],
        screen_color: [0.0, 0.0, 0.0, 0.0],
        masks: Vec::new(),
        vertices,
        indices: part.indices.iter().flatten().copied().collect(),
    }
}

/// The resources a frame built by [`snapshot`] draws from.
///
/// A background is optional and belongs to the person, not to the cat: the
/// panel draws it across the canvas rectangle before any drawable, so it needs
/// nothing but a path and a size.
pub fn resources(
    palette_path: PathBuf,
    texture_id: TextureId,
    background: Option<BackgroundAsset>,
) -> RenderResources {
    RenderResources {
        textures: vec![TextureAsset {
            id: texture_id,
            path: palette_path,
            width: crate::palette::TEXTURE_WIDTH,
            height: crate::palette::TEXTURE_HEIGHT,
        }],
        key_assets: Vec::new(),
        background,
    }
}

/// Fits a picture into the canvas rectangle and writes it where the render
/// layer can load it.
///
/// The panel stretches the background across the canvas, so anything that is
/// not already the canvas's shape arrives distorted. Covering the canvas -
/// cropping the overflow rather than letterboxing it - is what keeps a photo of
/// the sky from turning into a photo of a squashed sky, and it costs the edges
/// nobody was looking at rather than bars on every side.
///
/// Returns the size of the file it wrote.
pub fn write_background_png(source: &Path, destination: &Path) -> std::io::Result<(u32, u32)> {
    let picture = image::ImageReader::open(source)
        .map_err(|error| std::io::Error::other(format!("opening {}: {error}", source.display())))?
        .with_guessed_format()
        .map_err(|error| std::io::Error::other(format!("reading {}: {error}", source.display())))?
        .decode()
        .map_err(|error| {
            std::io::Error::other(format!("decoding {}: {error}", source.display()))
        })?;

    let canvas_aspect = CANVAS_WIDTH / CANVAS_HEIGHT;
    // The canvas is square, so this is 512 by 512 today - but the arithmetic is
    // written against the canvas so it stays right if it ever stops being square.
    let (width, height) = if canvas_aspect >= 1.0 {
        (
            BACKGROUND_EDGE,
            (BACKGROUND_EDGE as f32 / canvas_aspect).round().max(1.0) as u32,
        )
    } else {
        (
            (BACKGROUND_EDGE as f32 * canvas_aspect).round().max(1.0) as u32,
            BACKGROUND_EDGE,
        )
    };

    let fitted = picture.resize_to_fill(width, height, image::imageops::FilterType::Lanczos3);
    let rgba = fitted.to_rgba8();
    // Same reason as the palette: the caller stages through a `.png.tmp` name,
    // so the encoder cannot be inferred from the extension.
    rgba.save_with_format(destination, image::ImageFormat::Png)
        .map_err(|error| {
            std::io::Error::other(format!("writing {}: {error}", destination.display()))
        })?;
    Ok((rgba.width(), rgba.height()))
}

/// Writes the swatch row as a PNG, which is how the render layer loads textures:
/// by path, validated once at load.
pub fn write_palette_png(palette: &Palette, path: &Path) -> std::io::Result<()> {
    let pixels = palette.pixels();
    let image = image::RgbaImage::from_raw(
        crate::palette::TEXTURE_WIDTH,
        crate::palette::TEXTURE_HEIGHT,
        pixels,
    )
    .ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "palette row does not match its declared size",
        )
    })?;
    // The caller writes through a sibling whose name ends in `.png.tmp`, so the
    // format cannot be inferred from the path: `save` would look at `.tmp`, find
    // no encoder for it, and fail every preparation of the cat. The encoder is
    // named here instead, which keeps the staging-file rename in the caller.
    image
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|error| std::io::Error::other(format!("writing {}: {error}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The canvas is square and the drawing area sits in the middle of it, so a
    /// background can fill a round panel instead of banding across it.
    #[test]
    fn the_canvas_is_square_with_the_picture_centred_in_it() {
        let canvas = canvas();
        assert_eq!(canvas.width, canvas.height);

        // The drawing area is the reference's 360x320 window, whose canvas y of
        // 0..320 maps to model y of 0..-2. The canvas reaches twenty pixels
        // above and below it, in equal measure - which is what keeps the cat
        // exactly where it was on the panel while making the rectangle square.
        let bounds = ModelBounds::from_canvas(canvas);
        let margin = canvas.height - crate::palette::DRAWING_HEIGHT;
        assert!((margin - 40.0).abs() < 1e-4, "the margin is {margin}");
        assert!((bounds.max_y - 20.0 / crate::palette::PIXELS_PER_UNIT).abs() < 1e-4);
        assert!((bounds.min_y + 2.125).abs() < 1e-4, "{bounds:?}");
        assert_eq!(bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y);
    }

    /// A picture is fitted to the canvas rather than sent as it arrived: the
    /// panel stretches it across the rectangle, so anything else arrives
    /// distorted, and a photograph is far more bytes than the panel can show.
    #[test]
    fn a_background_is_covered_into_the_canvas_shape() {
        let directory = std::env::temp_dir().join(format!(
            "bongocat-kurocat-background-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).expect("scratch directory");

        // 4:3 on purpose: covering the square canvas has to crop the sides, and
        // a letterboxed picture would show as bars instead.
        let source = directory.join("picture.png");
        let wide = image::RgbaImage::from_fn(400, 300, |x, y| {
            image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])
        });
        wide.save_with_format(&source, image::ImageFormat::Png)
            .expect("write the picture");

        let fitted = directory.join("fitted.png.tmp");
        let (width, height) = write_background_png(&source, &fitted).expect("the picture fits");
        assert_eq!((width, height), (512, 512));
        // Read back by content, not by extension: the staged name ends in `.tmp`
        // and the bytes are what the panel will decode once it is renamed.
        let read_back = image::ImageReader::open(&fitted)
            .expect("the fitted picture opens")
            .with_guessed_format()
            .expect("the fitted picture is sniffable")
            .decode()
            .expect("the fitted picture decodes");
        assert_eq!(read_back.width(), 512);
        assert_eq!(read_back.height(), 512);

        // Something that is not a picture is a refusal, not a panic and not a
        // silently unchanged file.
        let text = directory.join("notes.png");
        std::fs::write(&text, b"this is not a picture").expect("write the text");
        assert!(write_background_png(&text, &fitted).is_err());

        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_file(&text);
        let _ = std::fs::remove_file(&fitted);
        let _ = std::fs::remove_dir(&directory);
    }

    /// The background travels as part of the resources, so a frame that names it
    /// is a model the panel can load in one piece.
    #[test]
    fn the_resources_carry_the_background_when_there_is_one() {
        let model = crate::KurocatModel::new(crate::palette::Appearance::default());
        let palette = std::path::PathBuf::from("palette.png");
        assert!(model.resources(palette.clone()).background.is_none());

        let with = model.resources_with_background(
            palette,
            std::path::PathBuf::from("background.png"),
            (512, 512),
        );
        let background = with.background.expect("a background");
        assert_eq!(background.width, 512);
        assert_eq!(background.height, 512);
        assert_eq!(with.textures.len(), 1, "the background is not a texture");
    }

    /// The runtime stages the palette beside its final name and renames it into
    /// place, so the file the encoder is handed ends in `.png.tmp`. Writing that
    /// path used to fail outright: the encoder was chosen from the extension and
    /// `.tmp` has none, which turned every preparation of the cat into a model
    /// load failure.
    #[test]
    fn writes_through_a_staging_name_without_a_png_suffix() {
        let directory =
            std::env::temp_dir().join(format!("bongocat-kurocat-adapt-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("scratch directory");

        let path = directory.join("palette.png.tmp");
        let palette = Palette::new(crate::palette::Appearance::default());
        write_palette_png(&palette, &path).expect("a staging name must still encode as PNG");

        let bytes = std::fs::read(&path).expect("read back the palette");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "the file is a PNG");

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&directory);
    }
}
