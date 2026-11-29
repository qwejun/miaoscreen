"""Bake the keycap legends at the size the panel draws them.

The reference sets a legend with GDI+ at 5.2 pixels for a single character and
3.9 for a word, in the pixels of a 360 wide canvas (`CatRenderer.hpp:375`). Its
capital is therefore 3.7 canvas pixels tall - about eight device pixels on the
panel - and a one-bit six by seven grid has nothing to say at that size.

So the legends get their own cells: sixteen texels square, ten rows of capital,
with eight bits of coverage baked from `Segoe UI Bold` at four times the size
and reduced with a Lanczos window. The coverage that survives is antialiasing
the sampler would otherwise invent, and the strokes keep their real width
instead of being snapped to whole texels.

Layout of `assets/legend_atlas.bin`, one record per entry of `CHARSET` in
`src/legend_glyphs.rs`, in the same order:
    1 byte   advance width in texels (0 = no glyph)
    256 bytes coverage, row major, 0 = no ink
"""

from __future__ import annotations

import re
import struct
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

CELL = 16
SUPERSAMPLE = 4
# Rows above the baseline carry the capital; three more below it take a
# descender, which `space` and `p` need.
BASELINE = 13
INK_ROWS = 10
# A legend is shown at about eight device pixels, where a hairline is thinner
# than a pixel: the outline arrows (shift, caps lock) come out of the reduction
# at half coverage and wash out to a grey mark. Multiplying the coverage is what
# a small-size text renderer does to a stem it cannot fit - here it turns a
# half-covered line into a solid one and leaves a full stroke where it was, and
# it is applied to every cell so the weight of a word does not change next to
# the weight of a symbol.
DARKEN = 1.9

HERE = Path(__file__).resolve().parent
CRATE = HERE.parent / "crates" / "bongocat-kurocat"
CHARSET_RS = CRATE / "src" / "legend_glyphs.rs"
OUT = CRATE / "assets" / "legend_atlas.bin"

# The same fallback order the badges use: the bold UI face first, then the
# symbol face the modifier keys live on.
FACES = [
    ("C:/Windows/Fonts/segoeuib.ttf", 0),
    ("C:/Windows/Fonts/seguisym.ttf", 0),
    ("C:/Windows/Fonts/arialbd.ttf", 0),
    ("C:/Windows/Fonts/tahomabd.ttf", 0),
]


def charset() -> list[str]:
    """The characters `CHARSET` names, in atlas order."""
    source = CHARSET_RS.read_text(encoding="utf-8")
    body = source[source.index("pub const CHARSET"):]
    body = body[: body.index("];")]
    out = []
    for raw in re.finditer(r"'((?:\\.|[^'])+)'", body):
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

    A missing glyph still renders - as an empty box - so "did it draw anything"
    cannot tell a good face from a bad one. Comparing against a private-use code
    point, which no UI face carries, can.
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
        # be asked for SUPERSAMPLE times the size.
        font = ImageFont.truetype(font_path, point_size * SUPERSAMPLE)
        canvas = Image.new("L", (big * 6, big), 0)
        ImageDraw.Draw(canvas).text(
            (big * 2, BASELINE * SUPERSAMPLE),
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
    # A glyph wider than the cell is drawn smaller rather than clipped.
    widest = (CELL - 1) * SUPERSAMPLE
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
    cell = window.resize((CELL, CELL), Image.LANCZOS)
    return cell.point(lambda value: min(255, round(value * DARKEN))), texels


def render(ch: str, font_path: str) -> tuple[Image.Image, int] | None:
    made = _draw(ch, font_path)
    if made is None:
        return None
    box = tofu(font_path)
    if box is not None and made[0].tobytes() == box:
        return None
    return made


def main() -> int:
    chars = charset()
    records = []
    missing = []
    for ch in chars:
        made = None
        for path, _ in FACES:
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

    # A contact sheet drawn at the size the panel shows it: eight times the
    # cell is a magnified look, one times is what the deck gets.
    cols = 12
    rows = (len(records) + cols - 1) // cols
    zoom = 6
    sheet = Image.new("RGB", (cols * (CELL * zoom + 10), rows * (CELL * zoom + 18)), (245, 245, 242))
    draw = ImageDraw.Draw(sheet)
    label = ImageFont.truetype("C:/Windows/Fonts/msyhbd.ttc", 12)
    for i, (ch, (texels, coverage)) in enumerate(zip(chars, records)):
        cell = Image.frombytes("L", (CELL, CELL), coverage)
        x = (i % cols) * (CELL * zoom + 10) + 4
        y = (i // cols) * (CELL * zoom + 18) + 4
        draw.rectangle([x, y, x + CELL * zoom, y + CELL * zoom], fill=(255, 255, 255))
        grown = cell.resize((CELL * zoom, CELL * zoom), Image.NEAREST)
        sheet.paste(Image.new("RGB", grown.size, (30, 30, 32)), (x, y), grown)
        draw.text(
            (x + CELL * zoom // 2, y + CELL * zoom + 1),
            f"{ch} {texels}",
            font=label,
            fill=(110, 110, 118),
            anchor="mt",
        )
    out = CRATE.parent.parent / "target" / "legend-atlas-preview.png"
    sheet.save(out)
    print("preview ->", out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
