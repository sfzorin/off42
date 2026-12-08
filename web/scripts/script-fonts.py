#!/usr/bin/env python3
"""Builds the fallback fonts LBL42 loads in the browser for scripts its label fonts lack (public/fonts/scripts).

Usage: python3 -E script-fonts.py [--lock] [--cache DIR] [--out DIR]

The label fonts cover Latin, Greek and Cyrillic. For Chinese/Japanese, Korean, Arabic, Hebrew, Thai, Indic and other
scripts the label42 core (rust/crates/label42/src/scripts.rs) and DOC42's PDF fonts
(rust/crates/doc42-core/src/rich/pdf/fonts.rs, which adds Noto Emoji) name one Noto file per script (`web`); the page fetches
that file only when a label's text needs it (`neededScripts`) and hands it to the engine. This script downloads the
Noto variable fonts from google/fonts at a pinned commit, checks them against script-fonts.lock.json (--lock rewrites
it), cuts each to its static Regular instance (wght 400, wdth 100; Noto declares no Reserved Font Name, so a modified
version may keep the name) and writes <out>/<web name> plus the OFL licence. Needs fontTools.
"""
import argparse
import hashlib
import io
import json
import os
import re
import sys
import urllib.request

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

HERE = os.path.dirname(os.path.abspath(__file__))
WEB = os.path.dirname(HERE)
RUST = os.path.join(os.path.dirname(WEB), "rust")
COMMIT = "ea38d571f5afd617cab890d5e86377c75ced3e99"
BASE = f"https://raw.githubusercontent.com/google/fonts/{COMMIT}/ofl/"
LOCK = os.path.join(HERE, "script-fonts.lock.json")

# Web file name (scripts.rs) -> google/fonts directory and file.
SOURCES = {
    "NotoSansSC-Regular.ttf": ("notosanssc", "NotoSansSC[wght].ttf"),
    "NotoSansKR-Regular.ttf": ("notosanskr", "NotoSansKR[wght].ttf"),
    "NotoSansArabic-Regular.ttf": ("notosansarabic", "NotoSansArabic[wdth,wght].ttf"),
    "NotoSansHebrew-Regular.ttf": ("notosanshebrew", "NotoSansHebrew[wdth,wght].ttf"),
    "NotoSansThai-Regular.ttf": ("notosansthai", "NotoSansThai[wdth,wght].ttf"),
    "NotoSansLao-Regular.ttf": ("notosanslao", "NotoSansLao[wdth,wght].ttf"),
    "NotoSansKhmer-Regular.ttf": ("notosanskhmer", "NotoSansKhmer[wdth,wght].ttf"),
    "NotoSansMyanmar-Regular.ttf": ("notosansmyanmar", "NotoSansMyanmar[wdth,wght].ttf"),
    "NotoSansDevanagari-Regular.ttf": ("notosansdevanagari", "NotoSansDevanagari[wdth,wght].ttf"),
    "NotoSansBengali-Regular.ttf": ("notosansbengali", "NotoSansBengali[wdth,wght].ttf"),
    "NotoSansGurmukhi-Regular.ttf": ("notosansgurmukhi", "NotoSansGurmukhi[wdth,wght].ttf"),
    "NotoSansGujarati-Regular.ttf": ("notosansgujarati", "NotoSansGujarati[wdth,wght].ttf"),
    "NotoSansOriya-Regular.ttf": ("notosansoriya", "NotoSansOriya[wdth,wght].ttf"),
    "NotoSansTamil-Regular.ttf": ("notosanstamil", "NotoSansTamil[wdth,wght].ttf"),
    "NotoSansTelugu-Regular.ttf": ("notosanstelugu", "NotoSansTelugu[wdth,wght].ttf"),
    "NotoSansKannada-Regular.ttf": ("notosanskannada", "NotoSansKannada[wdth,wght].ttf"),
    "NotoSansMalayalam-Regular.ttf": ("notosansmalayalam", "NotoSansMalayalam[wdth,wght].ttf"),
    "NotoSansSinhala-Regular.ttf": ("notosanssinhala", "NotoSansSinhala[wdth,wght].ttf"),
    "NotoSerifTibetan-Regular.ttf": ("notoseriftibetan", "NotoSerifTibetan[wght].ttf"),
    "NotoSansGeorgian-Regular.ttf": ("notosansgeorgian", "NotoSansGeorgian[wdth,wght].ttf"),
    "NotoSansArmenian-Regular.ttf": ("notosansarmenian", "NotoSansArmenian[wdth,wght].ttf"),
    "NotoSansEthiopic-Regular.ttf": ("notosansethiopic", "NotoSansEthiopic[wdth,wght].ttf"),
    "NotoSansSymbols2-Regular.ttf": ("notosanssymbols2", "NotoSansSymbols2-Regular.ttf"),
    "NotoEmoji-Regular.ttf": ("notoemoji", "NotoEmoji[wght].ttf"),
}
LICENCES = {"OFL.txt": ("notosansthai", "OFL.txt"), "NotoEmoji-OFL.txt": ("notoemoji", "OFL.txt")}


def fetch(url, cache):
    path = os.path.join(cache, hashlib.sha256(url.encode()).hexdigest()[:16] + "-" + re.sub(r"[^\w.-]", "_", os.path.basename(url)))
    if not os.path.exists(path):
        print(f"fetch {url}", file=sys.stderr)
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read()
        with open(path + ".part", "wb") as f:
            f.write(data)
        os.replace(path + ".part", path)
    with open(path, "rb") as f:
        return f.read()


def web_names():
    """The `web` file of every script in label42's scripts.rs and doc42-core's PDF fonts, so this list cannot drift
    from the cores."""
    with open(os.path.join(RUST, "crates/label42/src/scripts.rs"), encoding="utf-8") as f:
        names = set(re.findall(r'(?:true|false), "(Noto[^"]+)"', f.read()))
    with open(os.path.join(RUST, "crates/doc42-core/src/rich/pdf/fonts.rs"), encoding="utf-8") as f:
        names |= set(re.findall(r'script!\("[^"]+",\s*"[^"]+",\s*\'.\',\s*&\[[^\]]*\],\s*"([^"]+)"', f.read()))
    return sorted(names)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--lock", action="store_true", help="rewrite the lock file from the downloaded sources")
    parser.add_argument("--cache", default=os.path.join(RUST, "target/script-fonts-src"))
    parser.add_argument("--out", default=os.path.join(WEB, "public/fonts/scripts"))
    args = parser.parse_args()

    names = web_names()
    if names != sorted(SOURCES):
        sys.exit(f"scripts.rs and script-fonts.py name different files:\n core {names}\n here {sorted(SOURCES)}")
    os.makedirs(args.cache, exist_ok=True)
    lock = {} if args.lock else json.load(open(LOCK, encoding="utf-8"))
    os.makedirs(args.out, exist_ok=True)
    for name, (directory, file) in [*SOURCES.items(), *LICENCES.items()]:
        url = BASE + directory + "/" + urllib.request.quote(file)
        data = fetch(url, args.cache)
        digest = hashlib.sha256(data).hexdigest()
        if args.lock:
            lock[name] = {"url": url, "sha256": digest}
        elif lock.get(name, {}).get("sha256") != digest:
            sys.exit(f"{url} does not match script-fonts.lock.json (run with --lock after checking the new file)")
        target = os.path.join(args.out, name)
        if name in LICENCES:
            with open(target, "wb") as f:
                f.write(data)
            continue
        font = TTFont(io.BytesIO(data))
        if "fvar" in font:
            axes = {axis.axisTag: {"wght": 400, "wdth": 100}.get(axis.axisTag, axis.defaultValue) for axis in font["fvar"].axes}
            font = instancer.instantiateVariableFont(font, axes, updateFontNames=False)
        font.save(target)
    if args.lock:
        with open(LOCK, "w", encoding="utf-8") as f:
            json.dump(lock, f, indent=2, sort_keys=True)
            f.write("\n")


if __name__ == "__main__":
    main()
