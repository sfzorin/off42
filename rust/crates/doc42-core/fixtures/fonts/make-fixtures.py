#!/usr/bin/env python3
"""Regenerates the PDF test fonts in this folder (run from the repository root with fontTools installed).

The Noto subsets are cut from the web app's script fonts (web/public/fonts/scripts, SIL OFL 1.1, see Noto-OFL.txt);
the emoji face is drawn here as CFF outlines, so the PDF writer's cubic-to-quadratic conversion is tested."""
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.t2CharStringPen import T2CharStringPen
src = "web/public/fonts/scripts/"
out = "rust/crates/doc42-core/fixtures/fonts/"
sets = {
  "NotoSansArabic-Regular.ttf": "مرحبا بالعالم، هذا نص عربي ٠١٢٣٤٥٦٧٨٩ ،؛؟",
  "NotoSansHebrew-Regular.ttf": "שלום עולם, זה טקסט בעברית אבגדהוזחטיכלמנסעפצקרשת ךםןףץ",
  "NotoSansSC-Regular.ttf": "你好世界，这是中文。こんにちは世界、日本語のテキストです。カタカナ「」漢字",
}
for name, text in sets.items():
    opts = subset.Options()
    opts.layout_features = ["*"]
    opts.name_IDs = ["*"]
    opts.notdef_outline = True
    opts.hinting = False
    font = TTFont(src + name)
    s = subset.Subsetter(opts)
    s.populate(text=text + " ")
    s.subset(font)
    font.save(out + name.replace("-Regular", "-Subset"))
# A CFF (cubic) emoji test font made here: a round face and a thumb, as plain outlines.
fb = FontBuilder(1000, isTTF=False)
glyphs = [".notdef", "space", "smile", "thumb"]
fb.setupGlyphOrder(glyphs)
fb.setupCharacterMap({0x20: "space", 0x1F600: "smile", 0x1F44D: "thumb"})
def draw(kind):
    pen = T2CharStringPen(1000, None)
    if kind == "notdef":
        pen.moveTo((100, 0)); pen.lineTo((900, 0)); pen.lineTo((900, 800)); pen.lineTo((100, 800)); pen.closePath()
    elif kind == "smile":
        k = 0.5523
        cx, cy, r = 500, 350, 400
        pen.moveTo((cx + r, cy))
        pen.curveTo((cx + r, cy + r * k), (cx + r * k, cy + r), (cx, cy + r))
        pen.curveTo((cx - r * k, cy + r), (cx - r, cy + r * k), (cx - r, cy))
        pen.curveTo((cx - r, cy - r * k), (cx - r * k, cy - r), (cx, cy - r))
        pen.curveTo((cx + r * k, cy - r), (cx + r, cy - r * k), (cx + r, cy))
        pen.closePath()
    elif kind == "thumb":
        pen.moveTo((200, 0)); pen.lineTo((800, 0)); pen.lineTo((800, 500)); pen.lineTo((550, 500))
        pen.curveTo((600, 650), (600, 750), (500, 750)); pen.lineTo((350, 500)); pen.lineTo((200, 500)); pen.closePath()
    return pen.getCharString()

charstrings = {".notdef": draw("notdef"), "space": draw("space"), "smile": draw("smile"), "thumb": draw("thumb")}
fb.setupCFF("Off42TestEmoji-Regular", {"FullName": "Off42 Test Emoji"}, charstrings, {})
fb.setupHorizontalMetrics({".notdef": (1000, 100), "space": (300, 0), "smile": (1000, 100), "thumb": (1000, 200)})
fb.setupHorizontalHeader(ascent=900, descent=-200)
fb.setupNameTable({"familyName": "Off42 Test Emoji", "styleName": "Regular"})
fb.setupOS2(sTypoAscender=900, sTypoDescender=-200, usWinAscent=900, usWinDescent=200, fsType=0)
fb.setupPost()
fb.save(out + "Off42TestEmoji.otf")
