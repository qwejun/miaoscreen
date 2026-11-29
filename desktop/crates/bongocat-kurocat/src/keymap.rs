//! The keyboard the cat sits behind, and which paw works which half.
//!
//! The board is the reference's own: sixty-three keycaps in the Mac layout,
//! projected onto the deck's four corners so the rows are wider at the near edge
//! than at the far one. Every keycap carries an identity as well as a shape,
//! because a press has to be translated into two things the painter needs — an
//! index to shade, and a canvas point for a paw to reach for — and deriving
//! either from a running width would make the layout and the behaviour two
//! copies of one table.
//!
//! The layout is transcribed row for row from the reference so the two boards
//! agree keycap for keycap, including the two amber keys (Esc and Enter) that
//! are the only coloured ones on an otherwise cream deck.

use crate::geom::Pt;

/// One physical key the board draws.
///
/// Named for where the finger lands rather than for what the key types: this
/// layout is the Mac keyboard the cat owns, so the modifiers are Option, Command
/// and Fn, and a build on a different layout still shades the key in the same
/// place. That is also why the names are not HID usages — [`from_hid`] is the
/// one place the two vocabularies meet.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PhysicalKey {
    Escape,
    K1,
    K2,
    K3,
    K4,
    K5,
    K6,
    K7,
    K8,
    K9,
    K0,
    Minus,
    Equal,
    Backspace,
    Tab,
    Q,
    W,
    E,
    R,
    T,
    Y,
    U,
    I,
    O,
    P,
    LeftBracket,
    RightBracket,
    Backslash,
    CapsLock,
    A,
    S,
    D,
    F,
    G,
    H,
    J,
    K,
    L,
    Semicolon,
    Quote,
    Enter,
    LeftShift,
    Z,
    X,
    C,
    V,
    B,
    N,
    M,
    Comma,
    Period,
    Slash,
    RightShift,
    ArrowUp,
    LeftControl,
    LeftOption,
    LeftCommand,
    Space,
    RightCommand,
    RightOption,
    ArrowLeft,
    ArrowDown,
    ArrowRight,
}

/// One keycap, in the deck's unit square.
///
/// `x_units` is the left edge and `width_units` the width, both in the one key
/// unit the row is 15 of. Kept rather than pre-multiplied because the painter
/// needs the edges to inset a keycap and the centre to place a paw, and a
/// centre alone cannot give back its edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keycap {
    pub key: PhysicalKey,
    pub row: usize,
    pub x_units: f32,
    pub width_units: f32,
    /// One of the three keys the reference colours.
    pub amber: bool,
}

impl Keycap {
    /// The keycap's centre in the deck's unit square, before the board is turned
    /// to face the cat.
    fn normalized_center(&self) -> (f32, f32) {
        (
            (self.x_units + self.width_units * 0.5) / KEYBOARD_UNITS,
            (self.row as f32 + 0.5) / ROW_COUNT as f32,
        )
    }

    /// Where this key sits on the canvas, which is where a paw reaches for.
    pub fn center(&self) -> Pt {
        let (u, v) = self.normalized_center();
        // Facing the cat: the board is turned 180 degrees, so the spacebar row
        // lands nearest the viewer and both axes are mirrored.
        deck_point(1.0 - u, 1.0 - v)
    }
}

/// How many key units wide each row is. The rows all fill it, which is what
/// makes the board rectangular.
pub const KEYBOARD_UNITS: f32 = 15.0;
pub const ROW_COUNT: usize = 5;

/// Where the deck's four corners sit on the canvas, in the order
/// top-left, top-right, bottom-left, bottom-right. The far edge is narrower and
/// higher than the near one, which is the whole of the perspective.
const DECK: [Pt; 4] = [
    Pt::new(109.0, 238.0),
    Pt::new(281.0, 247.0),
    Pt::new(103.0, 282.0),
    Pt::new(286.0, 292.0),
];

/// Projects a point of the deck's unit square onto the canvas.
pub fn deck_point(u: f32, v: f32) -> Pt {
    let top = DECK[0].offset((DECK[1].x - DECK[0].x) * u, (DECK[1].y - DECK[0].y) * u);
    let bottom = DECK[2].offset((DECK[3].x - DECK[2].x) * u, (DECK[3].y - DECK[2].y) * u);
    Pt::new(
        top.x + (bottom.x - top.x) * v,
        top.y + (bottom.y - top.y) * v,
    )
}

/// The width and colour of each keycap, row by row, from the far row to the near
/// one. Transcribed from the reference's layout table; the identity is what
/// makes a press findable again.
const LAYOUT: [&[(PhysicalKey, f32, bool)]; ROW_COUNT] = [
    &[
        (PhysicalKey::Escape, 1.0, true),
        (PhysicalKey::K1, 1.0, false),
        (PhysicalKey::K2, 1.0, false),
        (PhysicalKey::K3, 1.0, false),
        (PhysicalKey::K4, 1.0, false),
        (PhysicalKey::K5, 1.0, false),
        (PhysicalKey::K6, 1.0, false),
        (PhysicalKey::K7, 1.0, false),
        (PhysicalKey::K8, 1.0, false),
        (PhysicalKey::K9, 1.0, false),
        (PhysicalKey::K0, 1.0, false),
        (PhysicalKey::Minus, 1.0, false),
        (PhysicalKey::Equal, 1.0, false),
        (PhysicalKey::Backspace, 2.0, false),
    ],
    &[
        (PhysicalKey::Tab, 1.5, false),
        (PhysicalKey::Q, 1.0, false),
        (PhysicalKey::W, 1.0, false),
        (PhysicalKey::E, 1.0, false),
        (PhysicalKey::R, 1.0, false),
        (PhysicalKey::T, 1.0, false),
        (PhysicalKey::Y, 1.0, false),
        (PhysicalKey::U, 1.0, false),
        (PhysicalKey::I, 1.0, false),
        (PhysicalKey::O, 1.0, false),
        (PhysicalKey::P, 1.0, false),
        (PhysicalKey::LeftBracket, 1.0, false),
        (PhysicalKey::RightBracket, 1.0, false),
        (PhysicalKey::Backslash, 1.5, false),
    ],
    &[
        (PhysicalKey::CapsLock, 1.75, false),
        (PhysicalKey::A, 1.0, false),
        (PhysicalKey::S, 1.0, false),
        (PhysicalKey::D, 1.0, false),
        (PhysicalKey::F, 1.0, false),
        (PhysicalKey::G, 1.0, false),
        (PhysicalKey::H, 1.0, false),
        (PhysicalKey::J, 1.0, false),
        (PhysicalKey::K, 1.0, false),
        (PhysicalKey::L, 1.0, false),
        (PhysicalKey::Semicolon, 1.0, false),
        (PhysicalKey::Quote, 1.0, false),
        (PhysicalKey::Enter, 2.25, true),
    ],
    &[
        (PhysicalKey::LeftShift, 2.25, false),
        (PhysicalKey::Z, 1.0, false),
        (PhysicalKey::X, 1.0, false),
        (PhysicalKey::C, 1.0, false),
        (PhysicalKey::V, 1.0, false),
        (PhysicalKey::B, 1.0, false),
        (PhysicalKey::N, 1.0, false),
        (PhysicalKey::M, 1.0, false),
        (PhysicalKey::Comma, 1.0, false),
        (PhysicalKey::Period, 1.0, false),
        (PhysicalKey::Slash, 1.0, false),
        (PhysicalKey::RightShift, 1.75, false),
        (PhysicalKey::ArrowUp, 1.0, false),
    ],
    &[
        (PhysicalKey::LeftControl, 1.25, false),
        (PhysicalKey::LeftOption, 1.25, false),
        (PhysicalKey::LeftCommand, 1.25, false),
        (PhysicalKey::Space, 6.25, false),
        (PhysicalKey::RightCommand, 1.0, false),
        (PhysicalKey::RightOption, 1.0, false),
        (PhysicalKey::ArrowLeft, 1.0, false),
        (PhysicalKey::ArrowDown, 1.0, false),
        (PhysicalKey::ArrowRight, 1.0, false),
    ],
];

/// Every keycap on the board, in draw order: row by row, left to right from the
/// cat's side.
pub fn keycaps() -> &'static [Keycap] {
    static KEYCAPS: std::sync::OnceLock<Vec<Keycap>> = std::sync::OnceLock::new();
    KEYCAPS.get_or_init(|| {
        let mut caps = Vec::with_capacity(63);
        for (row, entries) in LAYOUT.iter().enumerate() {
            let mut cursor = 0.0f32;
            for &(key, width, amber) in *entries {
                caps.push(Keycap {
                    key,
                    row,
                    x_units: cursor,
                    width_units: width,
                    amber,
                });
                cursor += width;
            }
        }
        caps
    })
}

/// Where a key sits on the canvas, or `None` for a key the board does not draw.
pub fn canvas_point(key: PhysicalKey) -> Option<Pt> {
    keycaps()
        .iter()
        .find(|cap| cap.key == key)
        .map(Keycap::center)
}

/// Whether the viewer-left paw works this key.
///
/// The board is drawn turned to face the cat: [`Keycap::center`] mirrors both
/// axes, so the left half of the layout table lands on the viewer's right. The
/// half a key belongs to is therefore decided by where its cap actually is
/// rather than by its place in that table, because the two disagree by design -
/// a key sent to the far paw reads as the cat missing it.
pub fn prefers_viewer_left_paw(key: PhysicalKey) -> bool {
    canvas_point(key).is_none_or(|point| point.x < crate::palette::CANVAS_WIDTH * 0.5)
}

/// The board key a HID Keyboard/Keypad usage presses, if the board draws it.
///
/// Keys outside this layout — the function row, the keypad, the Apple Fn key the
/// input layer folds to [`bongocat_render::GLOBE_KEY_USAGE`] — have no keycap to
/// shade and no point to reach for, so they are reported as absent rather than
/// mapped to the middle of the deck. A cat whose paw dives at empty space for
/// F5 would be reacting to something the picture cannot show.
pub fn from_hid(usage: u16) -> Option<PhysicalKey> {
    Some(match usage {
        0x04..=0x1d => LETTERS[(usage - 0x04) as usize],
        0x1e..=0x27 => DIGITS[(usage - 0x1e) as usize],
        0x28 => PhysicalKey::Enter,
        0x29 => PhysicalKey::Escape,
        0x2a => PhysicalKey::Backspace,
        0x2b => PhysicalKey::Tab,
        0x2c => PhysicalKey::Space,
        0x2d => PhysicalKey::Minus,
        0x2e => PhysicalKey::Equal,
        0x2f => PhysicalKey::LeftBracket,
        0x30 => PhysicalKey::RightBracket,
        0x31 => PhysicalKey::Backslash,
        0x33 => PhysicalKey::Semicolon,
        0x34 => PhysicalKey::Quote,
        0x35 => PhysicalKey::CapsLock,
        0x36 => PhysicalKey::Comma,
        0x37 => PhysicalKey::Period,
        0x38 => PhysicalKey::Slash,
        0x4f => PhysicalKey::ArrowRight,
        0x50 => PhysicalKey::ArrowLeft,
        0x51 => PhysicalKey::ArrowDown,
        0x52 => PhysicalKey::ArrowUp,
        0xe0 => PhysicalKey::LeftControl,
        0xe1 => PhysicalKey::LeftShift,
        0xe2 => PhysicalKey::LeftOption,
        0xe3 => PhysicalKey::LeftCommand,
        0xe5 => PhysicalKey::RightShift,
        0xe6 => PhysicalKey::RightOption,
        0xe7 => PhysicalKey::RightCommand,
        _ => return None,
    })
}

/// HID usages 0x04…0x1d, A through Z.
const LETTERS: [PhysicalKey; 26] = [
    PhysicalKey::A,
    PhysicalKey::B,
    PhysicalKey::C,
    PhysicalKey::D,
    PhysicalKey::E,
    PhysicalKey::F,
    PhysicalKey::G,
    PhysicalKey::H,
    PhysicalKey::I,
    PhysicalKey::J,
    PhysicalKey::K,
    PhysicalKey::L,
    PhysicalKey::M,
    PhysicalKey::N,
    PhysicalKey::O,
    PhysicalKey::P,
    PhysicalKey::Q,
    PhysicalKey::R,
    PhysicalKey::S,
    PhysicalKey::T,
    PhysicalKey::U,
    PhysicalKey::V,
    PhysicalKey::W,
    PhysicalKey::X,
    PhysicalKey::Y,
    PhysicalKey::Z,
];

/// HID usages 0x1e…0x27, the number row.
const DIGITS: [PhysicalKey; 10] = [
    PhysicalKey::K1,
    PhysicalKey::K2,
    PhysicalKey::K3,
    PhysicalKey::K4,
    PhysicalKey::K5,
    PhysicalKey::K6,
    PhysicalKey::K7,
    PhysicalKey::K8,
    PhysicalKey::K9,
    PhysicalKey::K0,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_fills_the_board() {
        for (row, entries) in LAYOUT.iter().enumerate() {
            let width: f32 = entries.iter().map(|(_, width, _)| *width).sum();
            assert!(
                (width - KEYBOARD_UNITS).abs() < 0.001,
                "row {row} is {width} units wide"
            );
        }
        assert_eq!(keycaps().len(), 63);
    }

    #[test]
    fn keys_do_not_overlap_and_stay_on_the_deck() {
        for cap in keycaps() {
            let left = deck_point(1.0 - (cap.x_units + cap.width_units) / KEYBOARD_UNITS, 0.0);
            let right = deck_point(1.0 - cap.x_units / KEYBOARD_UNITS, 0.0);
            assert!(left.x < right.x, "{:?} is mirrored", cap.key);
            let center = cap.center();
            assert!(
                center.x > 95.0 && center.x < 295.0,
                "{:?} sits at {center:?}",
                cap.key
            );
            assert!(
                center.y > 230.0 && center.y < 300.0,
                "{:?} sits at {center:?}",
                cap.key
            );
        }
    }

    #[test]
    fn the_amber_keys_are_the_ones_the_reference_colours() {
        let amber: Vec<PhysicalKey> = keycaps()
            .iter()
            .filter(|cap| cap.amber)
            .map(|cap| cap.key)
            .collect();
        assert_eq!(
            amber,
            [PhysicalKey::Escape, PhysicalKey::Enter]
                .into_iter()
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_press_finds_its_own_keycap() {
        for cap in keycaps() {
            assert_eq!(canvas_point(cap.key), Some(cap.center()));
        }
        assert_eq!(canvas_point(PhysicalKey::A).map(|_| ()), Some(()));
    }

    #[test]
    fn the_hid_table_covers_the_letters_digits_and_modifiers() {
        for (offset, key) in LETTERS.iter().enumerate() {
            assert_eq!(from_hid(0x04 + offset as u16), Some(*key));
        }
        for (offset, key) in DIGITS.iter().enumerate() {
            assert_eq!(from_hid(0x1e + offset as u16), Some(*key));
        }
        assert_eq!(from_hid(0x2c), Some(PhysicalKey::Space));
        assert_eq!(from_hid(0xe1), Some(PhysicalKey::LeftShift));
        // The function row is not on the board.
        assert_eq!(from_hid(0x3c), None);
        assert_eq!(from_hid(bongocat_render::GLOBE_KEY_USAGE), None);
    }

    #[test]
    fn each_hand_owns_the_half_it_can_reach() {
        // The board is drawn turned to face the cat, so the layout table's first
        // row (Esc) lands on the viewer's right and its last (Enter) on the
        // viewer's left. These six are the corners: if the paws and the picture
        // ever disagree about which half is which again, every press reaches
        // across the whole board and the cat looks like it is missing the keys.
        assert!(!prefers_viewer_left_paw(PhysicalKey::Escape));
        assert!(!prefers_viewer_left_paw(PhysicalKey::A));
        assert!(!prefers_viewer_left_paw(PhysicalKey::Space));
        assert!(prefers_viewer_left_paw(PhysicalKey::Enter));
        assert!(prefers_viewer_left_paw(PhysicalKey::K0));

        // Neither paw may end up idle: a side that owns nothing never moves.
        assert!(keycaps().iter().any(|cap| prefers_viewer_left_paw(cap.key)));
        assert!(
            keycaps()
                .iter()
                .any(|cap| !prefers_viewer_left_paw(cap.key))
        );
    }
}
