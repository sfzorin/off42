#!/usr/bin/env python3
"""Exports the OFF42 group mark drawn by scripts/make_icon.swift (`OFF42`: six lever-arch files, four and two, on a
shelf board, on ivory) wherever the suite rather than one editor is shown:

    Resources/OFF42/AppIcon.icns                                macOS (Apple icon grid, like the editors)
    ios/OFF42/Assets.xcassets/AppIcon.appiconset/icon-1024.png  combined iOS app, full square (iOS masks it)
    android/app/src/main/res/drawable-nodpi/ic_launcher_*.png   combined Android app, adaptive-icon foreground and
                                                                monochrome layers (background: drawable XML)
    web/public/favicon.svg, favicon.ico                         the web app
    <site>/public/favicon.ico, apple-touch-icon.png,            the website, when its checkout is given
    <site>/public/assets/favicon.svg, icon-192.png, icon-512.png

Sizes of 32 px and less use the script's simplified drawing. favicon.svg is written here from the same geometry,
simplified (no labels or rings); it has no text. Needs Pillow.

    python3 scripts/export-suite-icon.py [~/ai/off42-site]
"""
import pathlib
import shutil
import subprocess
import sys
import tempfile

from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parents[1]
SWIFT = ["swift", str(ROOT / "scripts" / "make_icon.swift")]

# PLANK42 at 32 px and less (scripts/make_icon.swift), in the icon body's 100-unit space.
FILES = ["#E8394B", "#F2812B", "#21A862", "#19A9BD", "#2F74E8", "#8A4CF2"]
TOPS = [18, 14.5, 17, 15.5, 14, 17]
W, GAP, GROUP_GAP, SHELF, BOARD = 11, 0.8, 10, 73, 10.5


def svg():
    k = 0.64  # 100 units onto the 64 × 64 view box, background to the edges
    x = 50 - (6 * W + 4 * GAP + GROUP_GAP) / 2
    files = []
    for i, (colour, top) in enumerate(zip(FILES, TOPS)):
        if i == 4:
            x += GROUP_GAP - GAP
        files.append(f'  <rect x="{x * k:.2f}" y="{top * k:.2f}" width="{W * k:.2f}" height="{(SHELF + 1.3 - top) * k:.2f}" '
                     f'rx=".9" fill="{colour.lower()}"/>')
        x += W + GAP
    board, low = SHELF * k, (SHELF + BOARD) * k
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <!-- OFF42: six lever-arch files, four and two, on a shelf (scripts/export-suite-icon.py). -->
  <defs>
    <linearGradient id="wall" x2="0" y2="1"><stop offset="0" stop-color="#fffcf3"/><stop offset="1" stop-color="#e9dfc9"/></linearGradient>
    <linearGradient id="board" x2="0" y2="1"><stop offset="0" stop-color="#dcc9a4"/><stop offset="1" stop-color="#c4ab80"/></linearGradient>
    <linearGradient id="shade" x2="0" y2="1"><stop offset="0" stop-color="#000" stop-opacity=".2"/><stop offset="1" stop-color="#000" stop-opacity="0"/></linearGradient>
    <clipPath id="body"><rect width="64" height="64" rx="14"/></clipPath>
  </defs>
  <g clip-path="url(#body)">
  <rect width="64" height="64" fill="url(#wall)"/>
  <rect y="{low:.2f}" width="64" height="4" fill="url(#shade)"/>
  <rect y="{board:.2f}" width="64" height="{BOARD * k:.2f}" fill="url(#board)"/>
  <rect y="{board:.2f}" width="64" height="{2.8 * k:.2f}" fill="#e6d6b6"/>
{chr(10).join(files)}
  </g>
</svg>
'''


def run(*args):
    subprocess.run([*SWIFT, *map(str, args)], check=True)


def rounded(image, radius=14 / 64):
    """The favicon's rounded square (rx 14 of 64), so .ico and PNG icons match favicon.svg."""
    mask = Image.new("L", (image.width * 4, image.height * 4), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, mask.width - 1, mask.height - 1), radius * mask.width, fill=255)
    out = image.convert("RGBA")
    out.putalpha(mask.resize(image.size, Image.Resampling.LANCZOS))
    return out


def main():
    site = pathlib.Path(sys.argv[1]).expanduser() if len(sys.argv) > 1 else None
    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)
        # macOS
        res = ROOT / "Resources" / "OFF42"
        run(res, "OFF42")
        subprocess.run(["iconutil", "-c", "icns", res / "AppIcon.iconset", "-o", res / "AppIcon.icns"], check=True)
        shutil.rmtree(res / "AppIcon.iconset")
        # Full squares, each size drawn on its own (small sizes are simplified)
        bleed = {}
        for px in (1024, 512, 192, 180, 48, 32, 16):
            run("--bleed", tmp / f"bleed-{px}.png", "OFF42", px)
            bleed[px] = Image.open(tmp / f"bleed-{px}.png").convert("RGBA")
        # iOS: opaque, no mask
        ios = ROOT / "ios/OFF42/Assets.xcassets/AppIcon.appiconset/icon-1024.png"
        bleed[1024].convert("RGB").save(ios, optimize=True)
        # Android adaptive layers
        run("--layer", tmp / "layer.png", "OFF42")
        layer = Image.open(tmp / "layer.png").convert("RGBA")
        drawable = ROOT / "android/app/src/main/res/drawable-nodpi"
        drawable.mkdir(parents=True, exist_ok=True)
        layer.save(drawable / "ic_launcher_foreground.png", optimize=True)
        alpha = layer.getchannel("A").point(lambda a: 255 if a >= 128 else 0)
        mono = Image.new("RGBA", layer.size, (255, 255, 255, 0))
        mono.putalpha(alpha)
        mono.save(drawable / "ic_launcher_monochrome.png", optimize=True)
        # Web app
        web = ROOT / "web/public"
        (web / "favicon.svg").write_text(svg(), encoding="utf-8")
        icons = []
        for px in (16, 32, 48):
            rounded(bleed[px]).save(tmp / f"fav-{px}.png")
            icons.append(tmp / f"fav-{px}.png")
        subprocess.run([sys.executable, ROOT / "scripts/make_ico.py", web / "favicon.ico", *icons], check=True)
        if site:
            assets = site / "public/assets"
            shutil.copyfile(web / "favicon.svg", assets / "favicon.svg")
            shutil.copyfile(web / "favicon.ico", site / "public/favicon.ico")
            rounded(bleed[192]).save(assets / "icon-192.png", optimize=True)
            rounded(bleed[512]).save(assets / "icon-512.png", optimize=True)
            bleed[180].convert("RGB").save(site / "public/apple-touch-icon.png", optimize=True)
    print("OFF42 group mark exported" + (f" (and to {site})" if site else ""))


if __name__ == "__main__":
    main()
