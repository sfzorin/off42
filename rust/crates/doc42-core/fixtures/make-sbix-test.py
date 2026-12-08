"""Writes sbix-test.ttf, a small sbix (Apple-style bitmap) font for the colour-glyph tests of doc42-core
(rich::pdf::fonts, rich::pdf::writer).

    python3 make-sbix-test.py sbix-test.ttf

Family "Off42 Sbix Test"; characters in the Supplementary Private Use Area (the layout keeps U+E000 and U+E001
for page numbers), so that registering the font in a test does not change which face other tests' text falls back
to. 1000 units per em; strikes of 20 and 40 pixels per em.
  U+F0000 'red'     PNG: solid red at 20 ppem, solid blue at 40 ppem (so the strike chosen shows in the colour)
  U+F0001 'same'    'dupe' of 'red'
  U+F0002 'half'    PNG: left half green, right half transparent
  U+F0003 'mirror'  'flip' (Apple's mirrored copy) of 'half': right half green
"""
import struct
import sys
import zlib

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import newTable
from fontTools.ttLib.tables.sbixGlyph import Glyph
from fontTools.ttLib.tables.sbixStrike import Strike


def png(width, height, pixel):
    """An RGBA PNG; pixel(x, y) gives (r, g, b, a)."""
    rows = b"".join(b"\x00" + b"".join(bytes(pixel(x, y)) for x in range(width)) for y in range(height))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    head = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def main(path):
    names = [".notdef", "red", "same", "half", "mirror"]
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(names)
    fb.setupCharacterMap({0xF0000: "red", 0xF0001: "same", 0xF0002: "half", 0xF0003: "mirror"})
    fb.setupGlyf({n: TTGlyphPen(None).glyph() for n in names})
    fb.setupHorizontalMetrics({n: (1000, 0) for n in names})
    fb.setupHorizontalHeader(ascent=900, descent=-200)
    fb.setupNameTable({"familyName": "Off42 Sbix Test", "styleName": "Regular", "psName": "Off42SbixTest-Regular"})
    fb.setupOS2(sTypoAscender=900, sTypoDescender=-200, usWinAscent=900, usWinDescent=200, fsType=0)
    fb.setupPost()
    sbix = newTable("sbix")
    sbix.version = 1
    sbix.flags = 1
    for ppem, colour in ((20, (255, 0, 0, 255)), (40, (0, 0, 255, 255))):
        strike = Strike(ppem=ppem, resolution=72)
        strike.glyphs["red"] = Glyph(glyphName="red", graphicType="png ", originOffsetX=0, originOffsetY=-4, imageData=png(ppem, ppem, lambda x, y: colour))
        strike.glyphs["same"] = Glyph(glyphName="same", graphicType="dupe", referenceGlyphName="red")
        half = png(ppem, ppem, lambda x, y: (0, 160, 0, 255) if x < ppem // 2 else (0, 0, 0, 0))
        strike.glyphs["half"] = Glyph(glyphName="half", graphicType="png ", imageData=half)
        strike.glyphs["mirror"] = Glyph(glyphName="mirror", graphicType="flip", referenceGlyphName="half")
        sbix.strikes[ppem] = strike
    fb.font["sbix"] = sbix
    fb.save(path)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "sbix-test.ttf")
