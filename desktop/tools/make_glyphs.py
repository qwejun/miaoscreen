"""Rasterise the keycap legends into a dot grid and emit Rust constants.

The reference draws its legends with `NSFont.systemFont(ofSize: 5.2, weight:
.semibold)`. That is roughly 3.7 canvas pixels of cap height, which on the
panel's 2x surface is about five rows - so a bitmap font of that size is both
faithful and dependency-free.

Two things this deliberately does not do:

* It never stretches a glyph to fill its cell. A five-row-tall "A" has only
  three columns of diagonal to work with if you crush it to three wide, and it
  comes out as bars. Width follows the font's own advance, so "I" stays one
  column and "M" fills six.
* It renders large and area-averages down instead of drawing at final size.
  PIL's hinting at five pixels collapses stems and disconnects strokes.

Run:  python tools/make_glyphs.py > crates/bongocat-kurocat/src/glyphs.rs
"""

from PIL import Image, ImageDraw, ImageFont

# Cell is 6 wide so "M" and "W" fit; five rows of cap height plus a row of
# breathing room above and below is what the reference's line box looks like.
#
# One consequence of that size: the cell has no room for lowercase. A lowercase
# x-height lands on two or three rows, where area-averaging fills the counters
# in - "space" came out as five solid blobs. Legends that the reference spells
# in words are therefore spelled in capitals here; see `legend_for` in the
# painter.
CELL_W, CELL_H = 6, 7
CAP_ROWS = 5
# Glyphs never use the last column: at six the strokes of "M" and "W" merge into
# a block, while five columns is the width bitmap letterforms are drawn for.
GLYPH_MAX_W = 5
RENDER = 96

BOLD = r"C:\Windows\Fonts\arialbd.ttf"

# The legends that are drawn rather than rasterised, one string per cell row.
#
# A cell is six dots wide and seven tall, and a capital only fills five of those
# rows. Scaled against that cap height the system fonts put a shift arrow's ink
# at a third of a capital's, which left one or two dots after the threshold -
# the panel showed an empty keycap where the reference shows an arrow. These
# follow the reference's shapes at the size the cell can hold instead: every
# stroke is a full dot and every head is two dots wide, which is the smallest
# an arrow can be and still read as one.
SYMBOL_ART = {
    "\u21e7": [  # shift: a solid arrow, as the reference draws it
        "......",
        "...#..",
        "..###.",
        ".#####",
        "...#..",
        "...#..",
        "......",
    ],
    "\u21ea": [  # caps lock: the same arrow, underlined
        "......",
        "...#..",
        "..###.",
        ".#####",
        "...#..",
        ".#####",
        "......",
    ],
    "\u21e5": [  # tab: an arrow running into the wall it travels to
        "......",
        ".....#",
        "...#.#",
        "######",
        "...#.#",
        ".....#",
        "......",
    ],
    "\u2303": [  # control: a chevron, the macOS glyph for it
        "......",
        "......",
        "..#...",
        ".#.#..",
        "#...#.",
        "......",
        "......",
    ],
    "\u2325": [  # option: a stroke that steps down to the right
        "......",
        "...#..",
        "..###.",
        ".#.#..",
        ".#....",
        "......",
        "......",
    ],
    "\u2318": [  # command: four loops around a centre square
        "......",
        "..#.#.",
        ".#.#.#",
        "...#..",
        ".#.#.#",
        "..#.#.",
        "......",
    ],
    "\u232b": [  # backspace: a heavy arrow, against the thin one arrow-left draws
        "......",
        "#.....",
        "##....",
        "#####.",
        "##....",
        "#.....",
        "......",
    ],
    "\u21b5": [  # return: down the right edge, then left along the bottom
        "......",
        "....#.",
        "....#.",
        "##..#.",
        ".####.",
        "......",
        "......",
    ],
    "\u2191": [  # up
        "......",
        "...#..",
        "..#.#.",
        ".#...#",
        "...#..",
        "...#..",
        "......",
    ],
    "\u2193": [  # down
        "......",
        "...#..",
        "...#..",
        ".#...#",
        "..#.#.",
        "...#..",
        "......",
    ],
    "\u2190": [  # left
        "......",
        "..#...",
        ".#....",
        "#####.",
        ".#....",
        "..#...",
        "......",
    ],
    "\u2192": [  # right
        "......",
        "...#..",
        "....#.",
        ".#####",
        "....#.",
        "...#..",
        "......",
    ],
}

CHARS = (
    [chr(c) for c in range(ord("A"), ord("Z") + 1)]
    + [str(d) for d in range(10)]
    + list("~-=[]\\;',./")
    + list(SYMBOL_ART)
)


def font_for(ch):
    return ImageFont.truetype(BOLD, RENDER)


def cap_height():
    """Ink height of "H", which is what every other glyph is scaled against."""
    box = Image.new("L", (RENDER * 3, RENDER * 3), 0)
    ImageDraw.Draw(box).text((RENDER, RENDER), "H", font=font_for("H"), fill=255, anchor="mm")
    bbox = box.getbbox()
    return bbox[3] - bbox[1]


CAP_HEIGHT = cap_height()


def ink(ch):
    """The glyph's ink, scaled to its final size. None if no font has it."""
    font = font_for(ch)
    box = Image.new("L", (RENDER * 3, RENDER * 3), 0)
    ImageDraw.Draw(box).text((RENDER, RENDER), ch, font=font, fill=255, anchor="mm")
    bbox = box.getbbox()
    if bbox is None:
        return None
    box = box.crop(bbox)
    scale = CAP_ROWS / CAP_HEIGHT
    # The column count comes from the font's advance, not from the ink. An ink
    # width gives "0" three columns, which is not enough room to keep the counter
    # open and it rasterises as a solid block; the advance gives it four, and the
    # hole survives. The ink is then scaled to that width, so a narrow glyph is
    # widened by a fraction rather than being given columns it cannot fill.
    width = min(GLYPH_MAX_W, max(1, round(font.getlength(ch) * scale)))
    height = max(1, round(box.height * scale))
    # Binarise before shrinking. Averaging the antialiased master lets the grey
    # fringe vote, and at four or five pixels of width that vote fills the
    # counters: "0" and "8" came out as solid blocks. Hard edges first, then
    # area-average, then threshold on the far side.
    box = box.point(lambda v: 255 if v >= 110 else 0)
    return box.resize((width, height), Image.BOX)


def rows_of(img):
    """Pack into CELL_H rows, bit CELL_W-1 = leftmost column, centred in the cell."""
    rows = [0] * CELL_H
    ox = (CELL_W - img.width) // 2
    oy = (CELL_H - img.height) // 2
    pixels = list(img.get_flattened_data())
    for y in range(img.height):
        bits = 0
        for x in range(img.width):
            if pixels[y * img.width + x] >= 96:
                bits |= 1 << (CELL_W - 1 - (ox + x))
        rows[oy + y] = bits
    return rows


print("//! Keycap legends, rasterised from the system font the reference draws them with.")
print("//!")
print("//! Generated by `tools/make_glyphs.py`; do not edit by hand. Each glyph is a")
print("//! %dx%d grid, one byte per row, bit %d = leftmost column." % (CELL_W, CELL_H, CELL_W - 1))
print()
print("pub const GLYPH_W: u32 = %d;" % CELL_W)
print("pub const GLYPH_H: u32 = %d;" % CELL_H)
print()
print("/// `(char, rows)` in this order; the atlas lays them out in the same order.")
print("pub const GLYPHS: &[(char, [u8; %d])] = &[" % CELL_H)

missing = []
for ch in CHARS:
    if ch in SYMBOL_ART:
        art = SYMBOL_ART[ch]
        assert len(art) == CELL_H and all(len(r) == CELL_W for r in art), ch
        rows = [int(r.replace("#", "1").replace(".", "0"), 2) for r in art]
    else:
        img = ink(ch)
        if img is None:
            missing.append(ch)
            continue
        rows = rows_of(img)
    escaped = ch.replace("\\", "\\\\").replace("'", "\\'")
    print("    ('%s', [%s])," % (escaped, ", ".join("0b" + format(r, "0%db" % CELL_W) for r in rows)))
print("];")
print()
if missing:
    print("// No installed font had: %r" % (missing,))
print("/// Where `ch` sits in [`GLYPHS`], if it is there at all.")
print("pub fn glyph_index(ch: char) -> Option<usize> {")
print("    GLYPHS.iter().position(|(candidate, _)| *candidate == ch)")
print("}")
