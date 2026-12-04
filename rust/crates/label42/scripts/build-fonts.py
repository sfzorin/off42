#!/usr/bin/env python3
"""Builds LBL42's bundled fonts from Google Fonts (SIL OFL) files.

Usage: python3 -I build-fonts.py <download dir> <output dir>

The download dir holds the files listed in FONTS as published at
https://github.com/google/fonts/tree/main/ofl (variable fonts are cut to static regular and bold instances).
Each font is subset to Latin, Latin-1, Latin Extended-A, Cyrillic, punctuation and the symbols labels use, without
hinting, so the core (and the web build) stays small. Needs fontTools.

Fonts whose licence declares a Reserved Font Name (OFL section 3: a Modified Version may not use that name) are not
modified: the original file is copied as <id>-regular.ttf (and <id>-bold.ttf when the family has a static bold). A
variable original keeps its weight axis, and the core draws bold from the same file at wght 700 (src/fonts.rs).
"""
import re
import os
import shutil
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

# id: (regular source, bold source or None, licence file); "[wght]" sources are instanced at 400 and 700.
FONTS = {
    # Inter comes from rust/crates/egui42/fonts (SemiBold serves as bold).
    "inter": ("Inter-Regular.ttf", "Inter-SemiBold.ttf", "Inter-OFL.txt"),
    "rubik": ("Rubik[wght].ttf", "Rubik[wght].ttf", "Rubik-OFL.txt"),
    "comfortaa": ("Comfortaa[wght].ttf", "Comfortaa[wght].ttf", "Comfortaa-OFL.txt"),
    "oswald": ("Oswald[wght].ttf", "Oswald[wght].ttf", "Oswald-OFL.txt"),
    "playfair": ("PlayfairDisplay[wght].ttf", "PlayfairDisplay[wght].ttf", "Playfair-OFL.txt"),
    "pt-serif": ("PT_Serif-Web-Regular.ttf", "PT_Serif-Web-Bold.ttf", "PTSerif-OFL.txt"),
    "caveat": ("Caveat[wght].ttf", "Caveat[wght].ttf", "Caveat-OFL.txt"),
    "amatic": ("AmaticSC-Regular.ttf", "AmaticSC-Bold.ttf", "AmaticSC-OFL.txt"),
    "lobster": ("Lobster-Regular.ttf", None, "Lobster-OFL.txt"),
}

UNICODES = (
    list(range(0x20, 0x7F))
    + list(range(0xA0, 0x180))
    + list(range(0x400, 0x460))
    + list(range(0x2010, 0x2028))
    + [0x2030, 0x2039, 0x203A, 0x20AC, 0x20BD, 0x2116, 0x2122, 0x2190, 0x2191, 0x2192, 0x2193, 0x2212, 0x2713, 0x00D7]
)


def build(src_dir, out_dir, source, weight, out_name):
    font = TTFont(os.path.join(src_dir, source))
    if "fvar" in font:
        axes = {a.axisTag: a for a in font["fvar"].axes}
        w = max(axes["wght"].minValue, min(axes["wght"].maxValue, weight))
        font = instancer.instantiateVariableFont(font, {"wght": w}, updateFontNames=False)
    options = subset.Options()
    options.hinting = False
    options.layout_features = ["kern", "liga", "calt", "ccmp", "locl", "mark", "mkmk"]
    options.name_IDs = ["*"]
    options.notdef_outline = True
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=UNICODES)
    subsetter.subset(font)
    path = os.path.join(out_dir, out_name)
    font.save(path)
    return os.path.getsize(path)


def reserved_name(licence_path):
    with open(licence_path, encoding="utf-8", errors="replace") as f:
        return re.search(r"with Reserved Font Names?\b", f.read(2000)) is not None


def copy_original(src_dir, out_dir, source, out_name):
    shutil.copy(os.path.join(src_dir, source), os.path.join(out_dir, out_name))
    return os.path.getsize(os.path.join(out_dir, out_name))


def main():
    src_dir, out_dir = sys.argv[1], sys.argv[2]
    os.makedirs(out_dir, exist_ok=True)
    for fid, (regular, bold, licence) in FONTS.items():
        for stale in (f"{fid}-regular.ttf", f"{fid}-bold.ttf"):
            if os.path.exists(os.path.join(out_dir, stale)):
                os.remove(os.path.join(out_dir, stale))
        if reserved_name(os.path.join(src_dir, licence)):
            size = copy_original(src_dir, out_dir, regular, f"{fid}-regular.ttf")
            if bold and bold != regular:
                size += copy_original(src_dir, out_dir, bold, f"{fid}-bold.ttf")
            shutil.copy(os.path.join(src_dir, licence), os.path.join(out_dir, f"{fid}-OFL.txt"))
            print(f"{fid}: {size // 1024} KB (original, Reserved Font Name)")
            continue
        size = build(src_dir, out_dir, regular, 400, f"{fid}-regular.ttf")
        if bold:
            size += build(src_dir, out_dir, bold, 700, f"{fid}-bold.ttf")
        shutil.copy(os.path.join(src_dir, licence), os.path.join(out_dir, f"{fid}-OFL.txt"))
        print(f"{fid}: {size // 1024} KB")


if __name__ == "__main__":
    main()
