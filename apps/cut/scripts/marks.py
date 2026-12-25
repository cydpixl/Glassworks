"""Adds the marks of the AI apps to the icon fonts, so they draw and tint like any other icon.
Usage: marks.py <folder with claude.svg, cursor.svg, openai.svg, t3.svg>   (needs fonttools)"""
import re
import sys
from pathlib import Path
from fontTools.misc.transform import Transform
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont

MARKS = {0xF8F0: ("claude", 24), 0xF8F1: ("openai", 24), 0xF8F2: ("cursor", 24), 0xF8F3: ("t3", 128)}
fonts = Path(__file__).parent.parent / "assets" / "fonts"
for name in ("Phosphor.ttf", "Phosphor-Fill.ttf"):
    f = TTFont(fonts / name)
    ref = f.getBestCmap()[0xE4F6]
    wide = f["hmtx"][ref][0]
    top, bottom = f["hhea"].ascent, f["hhea"].descent
    mid = (top + bottom) / 2
    for code, (what, box) in MARKS.items():
        d = re.findall(r'<path d="([^"]+)"', (Path(sys.argv[1]) / f"{what}.svg").read_text())[-1]
        k = wide * (0.80 if box == 24 else 1.05) / box
        pen = TTGlyphPen(None)
        # y runs down in a picture and up in a font
        to = Transform(k, 0, 0, -k, wide / 2 - k * box / 2, mid + k * box / 2)
        parse_path(d, TransformPen(Cu2QuPen(pen, wide / 2000, reverse_direction=True), to))
        g = "mark." + what
        order = f.getGlyphOrder()
        if g not in order:
            f.setGlyphOrder(order + [g])
        f["glyf"][g] = pen.glyph()
        f["hmtx"][g] = (wide, 0)
        for t in f["cmap"].tables:
            if t.isUnicode():
                t.cmap[code] = g
    f.save(fonts / name)
    print(name, wide, top, bottom)
