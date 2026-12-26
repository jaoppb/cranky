#!/usr/bin/env python3
"""Write one SVG per icon glyph of the pinned font, one text cell wide and one line high.

Usage: nix-shell -p 'python3.withPackages (p: [ p.fonttools ])' \
           --run 'python3 -I glyphs.py <font.ttf> <output folder> <code point in hex>...'

Figma has no MartianMono Nerd Font Mono, so its icons are these vectors.
"""

import pathlib
import sys

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont


def svg(font, code):
    glyphs = font.getGlyphSet()
    name = font.getBestCmap().get(code)
    if name is None:
        raise SystemExit(f"glyphs.py: the font has no glyph for {code:x}")
    ascender, descender = font["hhea"].ascender, font["hhea"].descender
    width, height = glyphs[name].width, ascender - descender
    pen = SVGPathPen(glyphs)
    # Font units grow upwards from the baseline, SVG downwards from the top.
    glyphs[name].draw(TransformPen(pen, (1, 0, 0, -1, 0, ascender)))
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}"><path fill="#c0caf5" d="{pen.getCommands()}"/></svg>\n'
    )


if __name__ == "__main__":
    if len(sys.argv) < 4:
        raise SystemExit(__doc__)
    font, folder = TTFont(sys.argv[1]), pathlib.Path(sys.argv[2])
    folder.mkdir(parents=True, exist_ok=True)
    for point in sys.argv[3:]:
        (folder / f"{point.lower()}.svg").write_text(svg(font, int(point, 16)))
