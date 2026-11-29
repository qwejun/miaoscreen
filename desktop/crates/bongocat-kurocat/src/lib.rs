//! A cat drawn from arithmetic.
//!
//! KuroCat's desktop pet is vector art painted at runtime: a silhouette that
//! deforms with the head, a keyboard projected in perspective, eyes whose pupils
//! dilate. Its four coats, three keyboards and six eye colours are colour
//! constants over that one geometry, not separate artwork - which is why they
//! cannot be imported as textures, and why porting the painter brings all of them
//! along for free.
//!
//! The output is deliberately not pixels. Everything is tessellated into the same
//! `vertices + indices + texture_id` frame a Live2D model produces, so the
//! overlay draws it with the backend it already has and the round panel
//! rasterises it without knowing a second format. Colours travel as uvs into a
//! sheet of swatches and lookup tables, because the contract has no per-vertex
//! colour.
//!
//! ```no_run
//! use bongocat_kurocat::{Appearance, KurocatModel};
//!
//! let mut cat = KurocatModel::new(Appearance::default());
//! cat.motion_mut().look_at(120.0, 60.0, 184.0, 126.0);
//! let frame = cat.advance(1.0 / 60.0);
//! assert!(!frame.drawables.is_empty());
//! ```
//!
//! Typing drives the picture: each paw springs towards the newest key held on its
//! half of the board, the keycap under a press lights and sinks, and the body
//! leans after whichever paw is working. See [`physics`] and [`keymap`].
//!
//! Where this build stops: no petting, and no reaction that needs the pointer
//! over the cat - the device-screen path carries taps at best. The third-paw
//! easter egg is here in both halves: a chord of three keys kicks a hind foot
//! at the third, and a fourth sends the tail over the board after it. The
//! coat patterns used to be on this list and are not any more: the reference's
//! mark tables are baked to [`coat_patterns`] and clipped to the silhouette, so
//! the two tabby coats wear their stripes. The face used to stop at the eyes and
//! now carries the reference's nose, closed mouth and open yawn, and the board
//! carries the sweep of backlight the reference runs under its keycaps. A cat
//! left alone long enough nods off and then folds up: the body flattens and
//! widens, the head comes down onto the paws and the tail wraps round the front.
//! That last pose is the one place the numbers are not the reference's own - it
//! has no sleeping silhouette to borrow, because the reference builds one out of
//! a torso this port does not have, so the curl is proportioned to this rig.
//! What is left of the reference's drawing - silhouette, ears, tail, eyes,
//! whiskers, legs, the board, the pressed keycaps, the paws that reach for them
//! and the flash of a raised mark - is geometry-for-geometry the reference's.

#![forbid(unsafe_code)]

pub mod badge_glyphs;
pub mod coat_patterns;
pub mod geom;
pub mod glyphs;
pub mod keymap;
pub mod legend_glyphs;
pub mod palette;
pub mod physics;

mod adapt;
mod painter;

pub use adapt::{
    PALETTE_TEXTURE, bounds, canvas, resources, snapshot, write_background_png, write_palette_png,
};
pub use keymap::PhysicalKey;
pub use painter::Part;
pub use palette::{Appearance, CoatTheme, EyeTheme, KeyboardTheme, Palette, Tone};
pub use physics::{CatView, Motion, Press, Spring, Spring2D};

/// Paints one pose without wrapping it in a model or a frame. The example
/// rasteriser and the tests both want the polygons themselves.
pub fn painter_parts(palette: &Palette, view: &CatView) -> Vec<Part> {
    painter::paint(palette, view, &Press::default(), &[], &[])
}

/// The same, with the keycaps a press has lit.
pub fn painter_parts_with(palette: &Palette, view: &CatView, press: &Press) -> Vec<Part> {
    painter::paint(palette, view, press, &[], &[])
}

/// The same, plus the keycaps in the air and the "z"s a sleeping cat gives off.
pub fn painter_parts_live(
    palette: &Palette,
    view: &CatView,
    press: &Press,
    badges: &[physics::Badge],
    sparkles: &[physics::Sparkle],
) -> Vec<Part> {
    painter::paint(palette, view, press, badges, sparkles)
}

use bongocat_render::{
    BackgroundAsset, KeyIdentity, KeyPressSet, RenderResources, RenderSnapshot, TextureId,
};

/// This model's palette lives at texture slot zero: nothing else in the frame
/// names a texture.
const PALETTE_TEXTURE_ID: TextureId = TextureId::new(0);

/// The model the product drives: appearance plus the springs that pose it.
pub struct KurocatModel {
    palette: Palette,
    motion: Motion,
}

impl KurocatModel {
    pub fn new(appearance: Appearance) -> Self {
        Self {
            palette: Palette::new(appearance),
            motion: Motion::new(),
        }
    }

    pub fn appearance(&self) -> Appearance {
        self.palette.appearance()
    }

    /// Switches skin in place. Rebuilding the palette is all it takes - the
    /// geometry does not depend on which coat is on.
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.palette = Palette::new(appearance);
    }

    pub fn motion_mut(&mut self) -> &mut Motion {
        &mut self.motion
    }

    /// Advances the springs and returns the frame to draw.
    pub fn advance(&mut self, dt: f32) -> RenderSnapshot {
        let view = self.motion.update(dt);
        self.frame(&view)
    }

    /// A frame for an explicit pose, without touching the springs.
    pub fn frame(&self, view: &CatView) -> RenderSnapshot {
        let parts = painter::paint(
            &self.palette,
            view,
            self.motion.press(),
            self.motion.badges(),
            self.motion.sparkles(),
        );
        snapshot(&self.palette, &parts, PALETTE_TEXTURE_ID)
    }

    /// A key went down: the paw on that half of the board reaches for it.
    pub fn press_key(&mut self, key: PhysicalKey) {
        self.motion.key_down(key);
    }

    pub fn release_key(&mut self, key: PhysicalKey) {
        self.motion.key_up(key);
    }

    /// Drops every held key, for the moment the product stops seeing the
    /// keyboard — otherwise the paws stay pinned to keys nobody is holding.
    pub fn release_all(&mut self) {
        self.motion.release_all();
    }

    /// Points the head at a cursor already normalised to −1…1.
    pub fn look_normalized(&mut self, x: f32, y: f32) {
        self.motion.look_normalized(x, y);
    }

    pub fn look_forward(&mut self) {
        self.motion.look_forward();
    }

    /// Brings the held set in line with what the keyboard reports now.
    ///
    /// The product's input is a level, not a stream of edges: it says which keys
    /// are down, and a frame that misses a transition must still land on the
    /// right picture. Diffing against what the springs already know keeps the
    /// press impulses on the frame a key actually went down.
    pub fn set_held(&mut self, keys: impl IntoIterator<Item = PhysicalKey>) {
        let wanted: std::collections::BTreeSet<PhysicalKey> = keys.into_iter().collect();
        let held: Vec<PhysicalKey> = self.motion.press().held().collect();
        for key in held {
            if !wanted.contains(&key) {
                self.motion.key_up(key);
            }
        }
        for key in wanted {
            if !self.motion.press().is_held(key) {
                self.motion.key_down(key);
            }
        }
    }

    /// The same, from the frame's own pressed set. Keys the board does not draw
    /// — the function row, the keypad, gamepad buttons — are dropped rather than
    /// mapped somewhere the picture cannot show.
    pub fn set_held_presses(&mut self, presses: KeyPressSet) {
        let keys = presses.iter().filter_map(|press| match press.key {
            KeyIdentity::Keyboard(usage) => keymap::from_hid(usage),
            KeyIdentity::Gamepad(_) => None,
        });
        self.set_held(keys);
    }

    /// The mouse buttons, as the product reports them every frame.
    pub fn set_mouse_buttons(&mut self, left: bool, right: bool) {
        self.motion.set_mouse_buttons(left, right);
    }

    pub fn palette_png(&self, path: &std::path::Path) -> std::io::Result<()> {
        write_palette_png(&self.palette, path)
    }

    /// Where a tone sits in the swatch row, for tests and for tooling that wants
    /// to read a colour back out.
    pub fn palette_uv(&self, tone: Tone) -> [f32; 2] {
        self.palette.uv(tone)
    }

    pub fn resources(&self, palette_path: std::path::PathBuf) -> RenderResources {
        resources(palette_path, PALETTE_TEXTURE_ID, None)
    }

    /// The same resources with a picture to draw under the cat.
    ///
    /// `fitted` is the file [`write_background_png`] produced, and `size` is
    /// what that call returned: the picture is already the canvas's shape, so
    /// the panel stretches it across the rectangle without distorting anything.
    pub fn resources_with_background(
        &self,
        palette_path: std::path::PathBuf,
        fitted: std::path::PathBuf,
        size: (u32, u32),
    ) -> RenderResources {
        resources(
            palette_path,
            PALETTE_TEXTURE_ID,
            Some(BackgroundAsset {
                path: fitted,
                width: size.0,
                height: size.1,
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bongocat_render::{RenderSnapshot, validate_render_snapshot};

    fn frame(appearance: Appearance, view: CatView) -> RenderSnapshot {
        KurocatModel::new(appearance).frame(&view)
    }

    #[test]
    fn every_coat_and_keyboard_produces_a_valid_frame() {
        for coat in CoatTheme::ALL {
            for keyboard in KeyboardTheme::ALL {
                for eyes in EyeTheme::ALL {
                    let appearance = Appearance {
                        coat,
                        keyboard,
                        eyes,
                    };
                    let model = KurocatModel::new(appearance);
                    let snapshot = model.frame(&CatView::rest());
                    let path = std::path::PathBuf::from(PALETTE_TEXTURE);
                    let resources = model.resources(path);
                    validate_render_snapshot(&resources, &snapshot).unwrap_or_else(|error| {
                        panic!("{appearance:?} produced an invalid frame: {error}")
                    });
                    assert!(
                        snapshot.drawables.len() > 60,
                        "{appearance:?} drew only {} parts",
                        snapshot.drawables.len()
                    );
                }
            }
        }
    }

    #[test]
    fn triangle_indices_stay_inside_their_own_drawable() {
        let snapshot = frame(Appearance::default(), CatView::rest());
        for drawable in &snapshot.drawables {
            assert!(
                !drawable.indices.is_empty(),
                "drawable {} is empty",
                drawable.id
            );
            for index in &drawable.indices {
                assert!(
                    usize::from(*index) < drawable.vertices.len(),
                    "drawable {} addresses vertex {index} of {}",
                    drawable.id,
                    drawable.vertices.len()
                );
            }
            assert_eq!(drawable.indices.len() % 3, 0);
        }
    }

    #[test]
    fn the_same_pose_draws_the_same_frame() {
        let view = CatView {
            yaw: 0.4,
            pitch: -0.2,
            hunt: 0.8,
            eye_open: 0.7,
            ..CatView::rest()
        };
        let appearance = Appearance {
            coat: CoatTheme::Siamese,
            keyboard: KeyboardTheme::RetroCream,
            eyes: EyeTheme::SoftAmber,
        };
        assert_eq!(frame(appearance, view), frame(appearance, view));
    }

    #[test]
    fn the_body_covers_a_sensible_share_of_the_canvas() {
        // A body that collapsed to nothing would still be a *valid* frame, so the
        // geometry needs its own check: the silhouette should span most of the
        // canvas height and sit on the seat.
        let palette = Palette::new(Appearance::default());
        let parts = painter::paint(&palette, &CatView::rest(), &Press::default(), &[], &[]);
        let body = parts
            .iter()
            .find(|part| part.tone == Tone::Body)
            .expect("the silhouette is painted");
        let xs: Vec<f32> = body.outline.iter().map(|point| point.x).collect();
        let ys: Vec<f32> = body.outline.iter().map(|point| point.y).collect();
        let width = xs.iter().cloned().fold(f32::MIN, f32::max)
            - xs.iter().cloned().fold(f32::MAX, f32::min);
        let height = ys.iter().cloned().fold(f32::MIN, f32::max)
            - ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!(width > 90.0, "body width {width}");
        assert!(height > 130.0, "body height {height}");
    }

    #[test]
    fn a_blink_shuts_the_eye_and_a_hunt_rounds_it() {
        let rest = frame(Appearance::default(), CatView::rest());
        let shut = frame(
            Appearance::default(),
            CatView {
                eye_open: 0.0,
                ..CatView::rest()
            },
        );
        let hunting = frame(
            Appearance::default(),
            CatView {
                hunt: 1.0,
                ..CatView::rest()
            },
        );
        // Shut eyes are drawn as lids rather than irises, which is one drawable
        // fewer per eye.
        assert!(shut.drawables.len() < rest.drawables.len());
        // Hunting adds a glint in each eye.
        assert!(hunting.drawables.len() > rest.drawables.len());
    }

    #[test]
    fn switching_skin_keeps_the_geometry() {
        let black = KurocatModel::new(Appearance::default());
        let mut siamese = KurocatModel::new(Appearance {
            coat: CoatTheme::Siamese,
            ..Appearance::default()
        });
        let black_frame = black.frame(&CatView::rest());
        let siamese_frame = siamese.frame(&CatView::rest());
        // Siamese adds six parts of its own - the warm rim, the seal-point face
        // mask, the nose and mouth its skin entry sets, and a dipped fill for
        // each of the two front legs; every other shape is identical.
        assert_eq!(
            siamese_frame.drawables.len(),
            black_frame.drawables.len() + 6
        );
        siamese.set_appearance(Appearance::default());
        assert_eq!(siamese.frame(&CatView::rest()), black_frame);
    }

    #[test]
    fn the_siamese_body_carries_a_gradient_the_flat_coats_do_not() {
        let span = |appearance: Appearance| {
            let palette = Palette::new(appearance);
            let parts = painter::paint(&palette, &CatView::rest(), &Press::default(), &[], &[]);
            let body = parts
                .iter()
                .find(|part| part.tone == Tone::Body)
                .expect("a silhouette");
            let frame = snapshot(&palette, std::slice::from_ref(body), TextureId::new(0));
            let drawable = &frame.drawables[0];
            let low = drawable
                .vertices
                .iter()
                .map(|vertex| vertex.uv[0])
                .fold(f32::MAX, f32::min);
            let high = drawable
                .vertices
                .iter()
                .map(|vertex| vertex.uv[0])
                .fold(f32::MIN, f32::max);
            high - low
        };

        let siamese = span(Appearance {
            coat: CoatTheme::Siamese,
            ..Appearance::default()
        });
        assert!(siamese > 0.1, "siamese body gradient spans only {siamese}");

        // A solid coat resolves every vertex of the same part to one swatch.
        assert_eq!(span(Appearance::default()), 0.0);
    }

    #[test]
    fn uvs_are_authored_for_the_panels_bottom_origin() {
        // The panel uploads the PNG's top row first and flips `v` in its vertex
        // shader, so the image row a uv reads is `(1 - v) * height`. Getting
        // this backwards is invisible on a one-pixel swatch strip and makes
        // every solid fill sample the last atlas row - the panel drew the
        // letters but neither the keycaps nor the cat.
        let palette = Palette::new(Appearance::default());
        let height = palette::TEXTURE_HEIGHT as f32;

        let solid = (1.0 - palette.uv(Tone::KeyFill)[1]) * height;
        assert!(
            solid < 1.0,
            "a solid fill must read the swatch row, reads row {solid}"
        );

        for character in ['A', '0', ';'] {
            let cell = Palette::glyph_cell(character).expect("legend");
            let top = (1.0 - cell[1]) * height;
            let bottom = (1.0 - (cell[1] + cell[3])) * height;
            assert!(top >= 1.0 - 1e-3, "{character} reads the swatch row");
            assert!(bottom > top, "{character} is upside down");
            assert!(
                bottom <= height + 1e-3,
                "{character} runs past the atlas at {bottom}"
            );
        }

        // The badge atlas sits under the legend grid and follows the same rule.
        let grid_end = 1.0 + 5.0 * crate::glyphs::GLYPH_H as f32;
        let badge_end =
            grid_end + crate::badge_glyphs::ROWS as f32 * crate::badge_glyphs::CELL as f32;
        for character in ['A', '0', '\u{2318}'] {
            let cell = Palette::badge_cell(character).expect("badge cell");
            let top = (1.0 - cell[1]) * height;
            let bottom = (1.0 - (cell[1] + cell[3])) * height;
            assert!(
                top >= grid_end - 1e-3,
                "{character:?} overlaps the legend grid at row {top}"
            );
            assert!(bottom > top, "{character:?} is upside down");
            assert!(
                bottom <= height + 1e-3,
                "{character:?} runs past the atlas at {bottom}"
            );
        }

        // The printed legends come last, and read the same way. A row too far
        // up and a legend samples the badge block instead - the letters on the
        // deck come out as whatever the badge above it happened to hold.
        for character in ['A', 's', '\u{21e7}'] {
            let cell = Palette::legend_cell(character).expect("legend cell");
            let top = (1.0 - cell[1]) * height;
            let bottom = (1.0 - (cell[1] + cell[3])) * height;
            assert!(
                top >= badge_end - 1e-3,
                "{character:?} overlaps the badge block at row {top}"
            );
            assert!(bottom > top, "{character:?} is upside down");
            assert!(
                bottom <= height + 1e-3,
                "{character:?} runs past the atlas at {bottom}"
            );
        }
    }

    #[test]
    fn the_palette_row_is_a_texture_the_contract_can_load() {
        let model = KurocatModel::new(Appearance::default());
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join(PALETTE_TEXTURE);
        model.palette_png(&path).expect("palette png");
        let image = image::open(&path).expect("readable png").to_rgba8();
        assert_eq!(image.width(), palette::TEXTURE_WIDTH);
        // The swatch row shares the image with the legend atlas underneath it,
        // which is why this is a texture rather than a one-pixel ramp: the
        // contract only carries vertices and a texture id, so the letters have
        // to travel as texels too.
        assert_eq!(image.height(), palette::TEXTURE_HEIGHT);
        assert!(image.height() > 1, "the legend atlas is missing");

        // The body swatch is opaque and differs per coat, which is the whole
        // point of baking the skins into the row.
        let body_uv = model.palette_uv(Tone::Body);
        let x = (body_uv[0] * palette::TEXTURE_WIDTH as f32) as u32;
        let black_body = image.get_pixel(x, 0).0;
        assert_eq!(black_body[3], 255);

        let siamese = KurocatModel::new(Appearance {
            coat: CoatTheme::Siamese,
            ..Appearance::default()
        });
        let siamese_path = directory.path().join("siamese.png");
        siamese.palette_png(&siamese_path).expect("palette png");
        let siamese_image = image::open(&siamese_path).expect("readable png").to_rgba8();
        assert_ne!(siamese_image.get_pixel(x, 0).0, black_body);
    }
}
