#!/usr/bin/env python3
"""Builds the off42 font library (rust/crates/fonts42/dist) from catalogue.json.

Usage: python3 -E build-fonts.py [--lock] [--cache DIR] [--out DIR]

Downloads every source file named in catalogue.json (into --cache, default rust/target/fonts42-src), checks it against
sources.lock.json (--lock rewrites that file from what was downloaded instead) and writes:

  dist/manifest.json             the catalogue with every file, its size and SHA-256 (read by the apps and the page)
  dist/previews.json             each font's name as SVG outline paths, for font menus that must not load the fonts
  dist/pack/<id>-<style>.ttf     the desktop pack: static TrueType faces with Latin, Greek and Cyrillic
  dist/web/<id>-<style>.<range>.woff2   browser files, split into latin / cyrillic / greek where the licence allows
  dist/licences/<id>-LICENSE.txt the licence of each font, shipped next to it

Fonts whose licence declares a Reserved Font Name (OFL section 3: a Modified Version may not use that name) are not
modified: the pack carries the original file and the browser gets the same font data as one WOFF2 file per face
(a format conversion, without subsetting or renaming). Other fonts are cut to static 400/700 instances, subset to the
scripts above without hinting, and named consistently (family = catalogue name, style = Regular/Bold/Italic/Bold
Italic) so every platform finds four faces of one family. Needs fontTools with brotli (WOFF2).
"""
import argparse
import hashlib
import io
import json
import os
import sys
import tarfile
import urllib.request

from fontTools import subset
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

HERE = os.path.dirname(os.path.abspath(__file__))
CRATE = os.path.dirname(HERE)
RUST = os.path.dirname(os.path.dirname(CRATE))

STYLES = {  # face key: (file style, weight, italic, display name)
    "regular": ("regular", 400, False, "Regular"),
    "bold": ("bold", 700, False, "Bold"),
    "italic": ("italic", 400, True, "Italic"),
    "boldItalic": ("bold-italic", 700, True, "Bold Italic"),
}


def span(a, b):
    return list(range(a, b + 1))


# Browser ranges. Latin carries punctuation, symbols and combining marks every script shares; it is always loaded.
RANGES = {
    "latin": span(0x20, 0x7E) + span(0xA0, 0x24F) + span(0x250, 0x2FF) + span(0x300, 0x36F) + span(0x1E00, 0x1EFF)
    + span(0x2000, 0x22FF) + span(0x2300, 0x23FF) + span(0x2460, 0x24FF) + span(0x2500, 0x25FF)
    + span(0x2600, 0x26FF) + span(0x2700, 0x27BF) + span(0x2C60, 0x2C7F) + span(0xA720, 0xA7FF)
    + span(0xFB00, 0xFB06) + [0xFEFF, 0xFFFD],
    "cyrillic": span(0x400, 0x52F) + span(0x1C80, 0x1C8F) + span(0x2DE0, 0x2DFF) + span(0xA640, 0xA69F)
    + span(0xFE2E, 0xFE2F),
    "greek": span(0x370, 0x3FF) + span(0x1F00, 0x1FFF),
}
PACK = sorted(set(c for r in RANGES.values() for c in r))
# Letters every font of the library must have (the library promises Latin and Cyrillic).
LATIN = "AaZz09ÀéßŁž€«»—"
CYRILLIC = "ЖжЯяЁёЇїҐґ№"
FEATURES = ["*"]


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def fetch(url, cache):
    name = hashlib.sha256(url.encode()).hexdigest()[:16] + "-" + os.path.basename(url).replace("[", "_").replace("]", "_")
    path = os.path.join(cache, name)
    if not os.path.exists(path):
        print(f"download {url}", file=sys.stderr)
        with urllib.request.urlopen(url, timeout=120) as r:
            data = r.read()
        with open(path + ".part", "wb") as f:
            f.write(data)
        os.replace(path + ".part", path)
    with open(path, "rb") as f:
        return f.read()


class Sources:
    def __init__(self, catalogue, cache, lock, update_lock):
        self.sources = catalogue["sources"]
        self.cache = cache
        self.lock = lock
        self.update_lock = update_lock
        self.archives = {}

    def check(self, key, data):
        digest = sha256(data)
        if self.update_lock:
            self.lock[key] = digest
        elif self.lock.get(key) != digest:
            sys.exit(f"{key}: SHA-256 {digest} does not match sources.lock.json ({self.lock.get(key)}); "
                     "run with --lock only after reviewing the new source.")
        return data

    def read(self, source, directory, name):
        src = self.sources[source]
        if src["url"].endswith(".tar.gz"):
            if source not in self.archives:
                data = self.check(src["url"], fetch(src["url"], self.cache))
                self.archives[source] = tarfile.open(fileobj=io.BytesIO(data), mode="r:gz")
            member = self.archives[source].getmember(f"{directory}/{name}")
            if not member.isfile():
                sys.exit(f"{directory}/{name} is not a file in {src['url']}")
            return self.archives[source].extractfile(member).read()
        url = src["url"] + directory + "/" + name
        return self.check(url, fetch(url, self.cache))


def reserved_name(licence_text):
    """Whether the licence declares a Reserved Font Name in the copyright header, before the licence body."""
    header = licence_text.split("SIL OPEN FONT LICENSE")[0]
    return "Reserved Font" in header


def set_names(font, family, style_name, weight, italic):
    name = font["name"]
    ps_family = "".join(ch for ch in family if ch.isalnum())
    ps_style = style_name.replace(" ", "")
    for record in list(name.names):
        if record.nameID in (16, 17, 21, 22, 25):
            name.removeNames(nameID=record.nameID)
    for nid, value in ((1, family), (2, style_name), (4, f"{family} {style_name}" if style_name != "Regular" else family),
                       (3, f"off42;{ps_family}-{ps_style}"), (6, f"{ps_family}-{ps_style}")):
        name.setName(value, nid, 3, 1, 0x409)
        name.setName(value, nid, 1, 0, 0)
    os2 = font["OS/2"]
    os2.usWeightClass = weight
    sel = os2.fsSelection & ~0b1100001  # clear italic (0), bold (5), regular (6)
    if italic:
        sel |= 1
    if weight >= 700:
        sel |= 1 << 5
    if not italic and weight < 700:
        sel |= 1 << 6
    os2.fsSelection = sel
    font["head"].macStyle = (1 if weight >= 700 else 0) | (2 if italic else 0)


def static_face(data, weight):
    font = TTFont(io.BytesIO(data))
    if "fvar" in font:
        limits = {}
        for axis in font["fvar"].axes:
            if axis.axisTag == "wght":
                limits["wght"] = max(axis.minValue, min(axis.maxValue, weight))
            else:
                limits[axis.axisTag] = axis.defaultValue
        font = instancer.instantiateVariableFont(font, limits, updateFontNames=False)
        for table in ("STAT", "MVAR", "HVAR", "avar"):
            if table in font:
                del font[table]
    return font


def subset_font(font, unicodes, flavor=None):
    options = subset.Options()
    options.hinting = False
    options.layout_features = FEATURES
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.glyph_names = False
    options.flavor = flavor
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=unicodes)
    subsetter.subset(font)
    return font


def save(font, path, flavor=None):
    font.flavor = flavor
    buffer = io.BytesIO()
    font.save(buffer)
    data = buffer.getvalue()
    with open(path, "wb") as f:
        f.write(data)
    return data


def compact_ranges(codepoints):
    out, start, prev = [], None, None
    for c in sorted(codepoints):
        if start is None:
            start = prev = c
        elif c == prev + 1:
            prev = c
        else:
            out.append((start, prev))
            start = prev = c
    if start is not None:
        out.append((start, prev))
    return ",".join(f"U+{a:X}" if a == b else f"U+{a:X}-{b:X}" for a, b in out)


def entry(path, data):
    return {"file": path, "bytes": len(data), "sha256": sha256(data)}


def preview_paths(font, text):
    """The text as one SVG path in em units scaled to 1000, baseline at y=0 (y grows down), and its advance."""
    glyph_set = font.getGlyphSet()
    cmap = font.getBestCmap()
    scale = 1000 / font["head"].unitsPerEm
    pen = SVGPathPen(glyph_set, lambda v: f"{round(v, 1):g}")
    x = 0
    for ch in text:
        g = cmap.get(ord(ch))
        if g is None:
            continue
        glyph_set[g].draw(TransformPen(pen, (scale, 0, 0, -scale, x, 0)))
        x += glyph_set[g].width * scale
    return {"d": pen.getCommands(), "advance": round(x, 1)}


def check_coverage(font, label, cyrillic):
    cmap = font.getBestCmap()
    missing = [c for c in LATIN + (CYRILLIC if cyrillic else "") if ord(c) not in cmap]
    if missing:
        sys.exit(f"{label} lacks {''.join(missing)}")


def build_font(info, sources, out):
    fid = info["id"]
    licence = sources.read(info["source"], info["dir"], info["licenceFile"])
    licence_path = f"licences/{fid}-LICENSE.txt"
    with open(os.path.join(out, licence_path), "wb") as f:
        f.write(licence)
    unmodified = reserved_name(licence.decode("utf-8", "replace"))
    record = {k: info[k] for k in ("id", "name", "category", "licence")}
    record["metric"] = info.get("metric", [])
    record["similar"] = info.get("similar", [])
    record["unmodified"] = unmodified
    record["licenceFile"] = licence_path
    record["source"] = sources.sources[info["source"]]["about"] + " " + info["dir"]
    record["faces"] = {}
    preview = None
    for key, source_name in info["faces"].items():
        style, weight, italic, style_name = STYLES[key]
        data = sources.read(info["source"], info["dir"], source_name)
        face = {"weight": weight, "italic": italic}
        if unmodified:
            if b"fvar" in data[:512]:
                sys.exit(f"{fid}: a variable font with a Reserved Font Name cannot be cut to static faces")
            font = TTFont(io.BytesIO(data))
            check_coverage(font, f"{fid} {style}", info.get("cyrillic", True))
            pack_path = f"pack/{fid}-{style}.ttf"
            with open(os.path.join(out, pack_path), "wb") as f:
                f.write(data)
            face["pack"] = entry(pack_path, data)
            web_path = f"web/{fid}-{style}.woff2"
            woff2 = save(TTFont(io.BytesIO(data)), os.path.join(out, web_path), "woff2")
            face["web"] = [dict(entry(web_path, woff2), range="all")]
            face["family"] = font["name"].getDebugName(16) or font["name"].getDebugName(1)
        else:
            font = static_face(data, weight)
            set_names(font, info["name"], style_name, weight, italic)
            subset_font(font, PACK)
            check_coverage(font, f"{fid} {style}", info.get("cyrillic", True))
            pack_path = f"pack/{fid}-{style}.ttf"
            packed = save(font, os.path.join(out, pack_path))
            face["pack"] = entry(pack_path, packed)
            face["family"] = info["name"]
            face["web"] = []
            for range_name, unicodes in RANGES.items():
                covered = set(font.getBestCmap().keys()) & set(unicodes)
                if not covered:
                    continue
                part = subset_font(TTFont(io.BytesIO(packed)), unicodes)
                web_path = f"web/{fid}-{style}.{range_name}.woff2"
                woff2 = save(part, os.path.join(out, web_path), "woff2")
                face["web"].append(dict(entry(web_path, woff2), range=range_name, unicodeRange=compact_ranges(covered)))
        if key == "regular":
            preview = preview_paths(font, info["name"])
        record["faces"][key] = face
    cmap = font.getBestCmap()
    record["scripts"] = [r for r, chars in (("latin", LATIN), ("cyrillic", CYRILLIC), ("greek", "ΑαΩω"))
                         if all(ord(c) in cmap for c in chars)]
    size = sum(f["pack"]["bytes"] for f in record["faces"].values())
    web = sum(w["bytes"] for f in record["faces"].values() for w in f["web"])
    print(f"{fid:20} pack {size // 1024:5} KB  web {web // 1024:5} KB{'  (unmodified)' if unmodified else ''}")
    return record, preview


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--lock", action="store_true", help="record the downloaded files' SHA-256 in sources.lock.json")
    parser.add_argument("--cache", default=os.path.join(RUST, "target", "fonts42-src"))
    parser.add_argument("--out", default=os.path.join(CRATE, "dist"))
    args = parser.parse_args()
    with open(os.path.join(CRATE, "catalogue.json"), encoding="utf-8") as f:
        catalogue = json.load(f)
    lock_path = os.path.join(CRATE, "sources.lock.json")
    lock = {}
    if os.path.exists(lock_path):
        with open(lock_path, encoding="utf-8") as f:
            lock = json.load(f)
    os.makedirs(args.cache, exist_ok=True)
    for sub in ("pack", "web", "licences"):
        directory = os.path.join(args.out, sub)
        os.makedirs(directory, exist_ok=True)
        for name in os.listdir(directory):
            os.remove(os.path.join(directory, name))
    sources = Sources(catalogue, args.cache, lock, args.lock)
    fonts, previews = [], {}
    for info in catalogue["fonts"]:
        record, preview = build_font(info, sources, args.out)
        fonts.append(record)
        previews[info["id"]] = preview
    manifest = {"version": 1, "ranges": {k: compact_ranges(v) for k, v in RANGES.items()}, "fonts": fonts}
    with open(os.path.join(args.out, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, ensure_ascii=False, indent=1, sort_keys=False)
        f.write("\n")
    with open(os.path.join(args.out, "previews.json"), "w", encoding="utf-8") as f:
        json.dump(previews, f, ensure_ascii=False, separators=(",", ":"))
    if args.lock:
        with open(lock_path, "w", encoding="utf-8") as f:
            json.dump(dict(sorted(lock.items())), f, indent=1)
            f.write("\n")
    total = sum(f["pack"]["bytes"] for r in fonts for f in r["faces"].values())
    print(f"{len(fonts)} fonts, desktop pack {total / 1048576:.1f} MB")


if __name__ == "__main__":
    main()
