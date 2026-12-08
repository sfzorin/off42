"""Writes colr-test.ttf, a small COLR/CPAL font for the colour-glyph tests of doc42-core (rich::pdf::colr).

    python3 make-colr-test.py colr-test.ttf

Glyphs (1000 units per em, all advancing 1000):
  'a'      U+0061  a plain outline (a square), not a colour glyph
  'A'      U+0041  COLRv0: a red square with a blue bar over its left half
  linear   U+1F600 COLRv1: a square filled with a linear gradient, red on the left to blue on the right
  radial   U+1F601 COLRv1: a square filled with a radial gradient, green in the middle to red at the edge
  sweep    U+1F602 COLRv1: a square filled with a sweep gradient, red at 0 degrees to blue at 360
  layers   U+1F603 COLRv1: layers: a translated, rotated square and a square composited "source in" over a bar
Palette 0: red, blue, green, yellow (opaque).
"""
import sys

from fontTools.colorLib.builder import buildCOLR, buildCPAL
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


def rect(x0, y0, x1, y1):
    pen = TTGlyphPen(None)
    pen.moveTo((x0, y0))
    pen.lineTo((x0, y1))
    pen.lineTo((x1, y1))
    pen.lineTo((x1, y0))
    pen.closePath()
    return pen.glyph()


def empty():
    return TTGlyphPen(None).glyph()


def stops(*entries):
    return {"Extend": "pad", "ColorStop": [{"StopOffset": o, "PaletteIndex": i, "Alpha": 1.0} for o, i in entries]}


def main(path):
    names = [".notdef", "a", "A", "sq", "bar", "linear", "radial", "sweep", "layers"]
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(names)
    fb.setupCharacterMap({0x61: "a", 0x41: "A", 0x1F600: "linear", 0x1F601: "radial", 0x1F602: "sweep", 0x1F603: "layers"})
    glyphs = {
        ".notdef": empty(),
        "a": rect(100, 0, 900, 800),
        "A": empty(),
        "sq": rect(100, 0, 900, 800),
        "bar": rect(100, 0, 500, 800),
        "linear": empty(),
        "radial": empty(),
        "sweep": empty(),
        "layers": empty(),
    }
    fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics({n: (1000, 0) for n in names})
    fb.setupHorizontalHeader(ascent=900, descent=-200)
    fb.setupNameTable({"familyName": "Colr Test", "styleName": "Regular", "psName": "ColrTest-Regular"})
    fb.setupOS2(sTypoAscender=900, sTypoDescender=-200, usWinAscent=900, usWinDescent=200, fsType=0)
    fb.setupPost()
    red, blue, green, yellow = (1.0, 0.0, 0.0, 1.0), (0.0, 0.0, 1.0, 1.0), (0.0, 1.0, 0.0, 1.0), (1.0, 1.0, 0.0, 1.0)
    fb.font["CPAL"] = buildCPAL([[red, blue, green, yellow]])

    def glyph(name, paint):
        return {"Format": 10, "Glyph": name, "Paint": paint}

    colour_glyphs = {
        "A": [("sq", 0), ("bar", 1)],
        "linear": glyph("sq", {"Format": 4, "ColorLine": stops((0.0, 0), (1.0, 1)), "x0": 100, "y0": 400, "x1": 900, "y1": 400, "x2": 100, "y2": 1200}),
        "radial": glyph("sq", {"Format": 6, "ColorLine": stops((0.0, 2), (1.0, 0)), "x0": 500, "y0": 400, "r0": 0, "x1": 500, "y1": 400, "r1": 400}),
        "sweep": glyph("sq", {"Format": 8, "ColorLine": stops((0.0, 0), (1.0, 1)), "centerX": 500, "centerY": 400, "startAngle": 0.0, "endAngle": 360.0}),
        "layers": {
            "Format": 1,
            "Layers": [
                {"Format": 14, "dx": 0, "dy": 0, "Paint": {"Format": 24, "angle": 0.0, "Paint": glyph("sq", {"Format": 2, "PaletteIndex": 3, "Alpha": 1.0})}},
                {
                    "Format": 32,
                    "CompositeMode": "src_in",
                    "SourcePaint": glyph("sq", {"Format": 2, "PaletteIndex": 2, "Alpha": 1.0}),
                    "BackdropPaint": glyph("bar", {"Format": 2, "PaletteIndex": 1, "Alpha": 1.0}),
                },
            ],
        },
    }
    fb.font["COLR"] = buildCOLR(colour_glyphs, glyphMap=fb.font.getReverseGlyphMap(), clipBoxes={"linear": (0, -100, 1000, 900)})
    fb.save(path)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "colr-test.ttf")
