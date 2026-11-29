"""Bake the floating keycap labels at badge resolution.

The keycap legends are a 6x7 one-bit grid: at cap size on the panel that is
about one texel per device pixel, which is what a bitmap wants. A floating badge
is three times that size, and the same grid stretched over it turns every stroke
into a band three pixels wide - which is why the badges read as mush while the
keys themselves read fine.

So badges get their own cells: 24x24 texels of 8-bit coverage, rendered from the
font the reference draws them with (Segoe UI Bold, `CatRenderer.hpp`). The panel
minifies 24 texels into roughly eighteen device pixels, so the coverage survives
as antialiasing instead of being invented by the sampler.

Layout of `assets/badge_atlas.bin`, one record per entry of `GLYPHS` in
`src/glyphs.rs`, in the same order:
    1 byte   advance width in texels (0 = no glyph, fall back to the grid)
    576 bytes coverage, row major, 0 = no ink
"""

from __future__ import annotations

import re
import struct
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

CELL = 24
SUPERSAMPLE = 4
BASELINE = 22  # rows below the baseline carry a descender; caps sit at 2..21
INK_ROWS = 20

HERE = Path(__file__).resolve().parent
CRATE = HERE.parent / "crates" / "bongocat-kurocat"
GLYPHS_RS = CRATE / "src" / "glyphs.rs"
OUT = CRATE / "assets" / "badge_atlas.bin"

# Bold UI face first, then the symbol face - the arrows and the modifier keys
# live there, and Segoe UI's own arrows are a different drawing.
FACES = [
    ("C:/Windows/Fonts/segoeuib.ttf", 0),
    ("C:/Windows/Fonts/seguisym.ttf", 0),
    ("C:/Windows/Fonts/arialbd.ttf", 0),
    ("C:/Windows/Fonts/tahomabd.ttf", 0),
]


def legend_chars() -> list[str]:
    """The characters `GLYPHS` carries, in atlas order."""
    source = GLYPHS_RS.read_text(encoding="utf-8")
    body = source[source.index("pub const GLYPHS"):]
    out = []
    for raw in re.finditer(r"\(\s*'((?:\\.|[^'])+)',\s*\[", body):
        token = raw.group(1)
        if token.startswith("\\u{"):
            out.append(chr(int(token[3:-1], 16)))
        elif token == "\\\\":
            out.append("\\")
        elif token == "\\'":
            out.append("'")
        else:
            out.append(token)
    return out


def cap_size(font_path: str) -> int:
    """The point size that puts a capital's height at INK_ROWS texels."""
    at100 = ImageFont.truetype(font_path, 100)
    _, top, _, bottom = at100.getbbox("H")
    ratio = (bottom - top) / 100.0
    return max(4, round(INK_ROWS / ratio))


_TOFU: dict[str, bytes | None] = {}


def tofu(font_path: str) -> bytes | None:
    """The cell a face draws for a code point it does not have.

    A missing glyph still renders - as an empty box - so "did it draw
    anything" cannot tell a good face from a bad one. Comparing against a
    private-use code point, which no UI face carries, can.
    """
    if font_path in _TOFU:
        return _TOFU[font_path]
    made = _draw("\ue000", font_path)
    _TOFU[font_path] = None if made is None else made[0].tobytes()
    return _TOFU[font_path]


def _draw(ch: str, font_path: str) -> tuple[Image.Image, int] | None:
    """One glyph as a `CELL` square, on the shared baseline.

    The cell is cropped around the *ink*, not around the advance: several
    symbols are a full em wide, and centring those on the advance box puts most
    of the glyph outside the cell.
    """
    big = CELL * SUPERSAMPLE
    size = cap_size(font_path)

    def paint(point_size: int) -> tuple[Image.Image, int]:
        # The canvas is drawn at SUPERSAMPLE times the cell, so the font has to
        # be asked for SUPERSAMPLE times the size: a size in pixels drawn onto a
        # four-times canvas would come out a quarter of the cell.
        font = ImageFont.truetype(font_path, point_size * SUPERSAMPLE)
        canvas = Image.new("L", (big * 5, big), 0)
        ImageDraw.Draw(canvas).text(
            (big, BASELINE * SUPERSAMPLE),
            ch,
            font=font,
            fill=255,
            anchor="ls",
        )
        return canvas, point_size

    try:
        canvas, size = paint(size)
    except OSError:
        return None
    if canvas.getbbox() is None:
        return None
    left, _, right, _ = canvas.getbbox()
    # A glyph wider than the cell is drawn smaller rather than clipped. This
    # only catches the modifier keys - a word set in this face is never wider
    # than its own cell.
    widest = (CELL - 2) * SUPERSAMPLE
    if right - left > widest:
        shrunk = max(4, round(size * widest / (right - left)))
        try:
            canvas, size = paint(shrunk)
        except OSError:
            return None
        if canvas.getbbox() is None:
            return None
        left, _, right, _ = canvas.getbbox()

    middle = (left + right) // 2
    half = big // 2
    window = canvas.crop((middle - half, 0, middle + half, big))
    advance = ImageFont.truetype(font_path, size * SUPERSAMPLE).getlength(ch)
    texels = max(1, min(CELL, round(advance / SUPERSAMPLE)))
    return window.resize((CELL, CELL), Image.LANCZOS), texels


def render(ch: str, font_path: str) -> tuple[Image.Image, int] | None:
    made = _draw(ch, font_path)
    if made is None:
        return None
    box = tofu(font_path)
    if box is not None and made[0].tobytes() == box:
        return None
    return made


def main() -> int:
    chars = legend_chars()
    records = []
    missing = []
    for ch in chars:
        made = None
        for path, index in FACES:
            try:
                made = render(ch, path)
            except OSError:
                continue
            if made is not None:
                break
        if made is None:
            missing.append(ch)
            records.append((0, bytes(CELL * CELL)))
            continue
        cell, texels = made
        records.append((texels, cell.tobytes()))

    OUT.parent.mkdir(parents=True, exist_ok=True)
    with OUT.open("wb") as handle:
        for texels, coverage in records:
            handle.write(struct.pack("B", texels))
            handle.write(coverage)

    print(f"{len(records)} glyphs -> {OUT} ({OUT.stat().st_size} bytes)")
    if missing:
        print("no face had: " + " ".join(f"{c!r}" for c in missing))

    # A contact sheet at four times the cell, so the shapes can be read.
    cols = 10
    rows = (len(records) + cols - 1) // cols
    zoom = 4
    sheet = Image.new("RGB", (cols * (CELL * zoom + 12), rows * (CELL * zoom + 20)), (245, 245, 242))
    draw = ImageDraw.Draw(sheet)
    label = ImageFont.truetype("C:/Windows/Fonts/msyhbd.ttc", 13)
    for i, (ch, (texels, coverage)) in enumerate(zip(chars, records)):
        cell = Image.frombytes("L", (CELL, CELL), coverage)
        x = (i % cols) * (CELL * zoom + 12) + 6
        y = (i // cols) * (CELL * zoom + 20) + 4
        draw.rectangle([x, y, x + CELL * zoom, y + CELL * zoom], fill=(255, 255, 255))
        grown = cell.resize((CELL * zoom, CELL * zoom), Image.NEAREST)
        sheet.paste(Image.new("RGB", grown.size, (30, 30, 32)), (x, y), grown)
        draw.text((x + CELL * zoom // 2, y + CELL * zoom + 2), f"{ch}", font=label, fill=(110, 110, 118), anchor="mt")
    sheet.save(CRATE.parent.parent / "target" / "badge-atlas-preview.png")
    print("preview ->", CRATE.parent.parent / "target" / "badge-atlas-preview.png")
    return 0


if __name__ == "__main__":
    sys.exit(main())
