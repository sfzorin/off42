#!/usr/bin/env python3
"""Builds resources/icons.json from icon-catalog.txt, own-icons.json and the Lucide icon package.

Usage: python3 build-icons.py <lucide-static package dir> <output json>

Lucide (https://lucide.dev, ISC licence) ships icons as SVG elements on a 24-unit grid; circles, rectangles, lines
and polylines become path data so the core draws every icon as plain paths.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def num(v):
    s = f"{float(v):.3f}".rstrip("0").rstrip(".")
    return "0" if s == "-0" else s


def element_path(tag, a):
    if tag == "path":
        return a["d"]
    if tag == "circle":
        cx, cy, r = float(a["cx"]), float(a["cy"]), float(a["r"])
        return f"M{num(cx - r)} {num(cy)}A{num(r)} {num(r)} 0 1 0 {num(cx + r)} {num(cy)}A{num(r)} {num(r)} 0 1 0 {num(cx - r)} {num(cy)}Z"
    if tag == "ellipse":
        cx, cy, rx, ry = float(a["cx"]), float(a["cy"]), float(a["rx"]), float(a["ry"])
        return f"M{num(cx - rx)} {num(cy)}A{num(rx)} {num(ry)} 0 1 0 {num(cx + rx)} {num(cy)}A{num(rx)} {num(ry)} 0 1 0 {num(cx - rx)} {num(cy)}Z"
    if tag == "rect":
        x, y, w, h = float(a.get("x", 0)), float(a.get("y", 0)), float(a["width"]), float(a["height"])
        rx = float(a.get("rx", a.get("ry", 0)))
        ry = float(a.get("ry", rx))
        rx, ry = min(rx, w / 2), min(ry, h / 2)
        if rx <= 0:
            return f"M{num(x)} {num(y)}H{num(x + w)}V{num(y + h)}H{num(x)}Z"
        return (f"M{num(x + rx)} {num(y)}H{num(x + w - rx)}A{num(rx)} {num(ry)} 0 0 1 {num(x + w)} {num(y + ry)}"
                f"V{num(y + h - ry)}A{num(rx)} {num(ry)} 0 0 1 {num(x + w - rx)} {num(y + h)}H{num(x + rx)}"
                f"A{num(rx)} {num(ry)} 0 0 1 {num(x)} {num(y + h - ry)}V{num(y + ry)}A{num(rx)} {num(ry)} 0 0 1 {num(x + rx)} {num(y)}Z")
    if tag == "line":
        return f"M{num(a['x1'])} {num(a['y1'])}L{num(a['x2'])} {num(a['y2'])}"
    if tag in ("polyline", "polygon"):
        pts = a["points"].replace(",", " ").split()
        pairs = [(pts[i], pts[i + 1]) for i in range(0, len(pts) - 1, 2)]
        d = "M" + " L".join(f"{num(x)} {num(y)}" for x, y in pairs)
        return d + ("Z" if tag == "polygon" else "")
    raise ValueError(f"unsupported element {tag}")


def main():
    lucide_dir, out = sys.argv[1], sys.argv[2]
    nodes = json.load(open(os.path.join(lucide_dir, "icon-nodes.json"), encoding="utf-8"))
    version = json.load(open(os.path.join(lucide_dir, "package.json"), encoding="utf-8"))["version"]
    own = json.load(open(os.path.join(HERE, "own-icons.json"), encoding="utf-8"))
    rows, categories, current = [], [], None
    for line in open(os.path.join(HERE, "icon-catalog.txt"), encoding="utf-8"):
        line = line.strip()
        if not line:
            continue
        parts = [p.strip() for p in line[2:].split("|")] if line.startswith("# ") else []
        if len(parts) == 3 and parts[0] and " " not in parts[0] and '"' not in line:
            categories.append({"id": parts[0], "en": parts[1], "ru": parts[2]})
            current = parts[0]
        elif not line.startswith("#"):
            rows.append((current, [p.strip() for p in line.split("|")]))
    # Names and search words come from the row that has them, wherever it is; sets from every row.
    icons, order = {}, []
    for _, parts in rows:
        key, source = parts[0], "lucide"
        if key.startswith("lbl42:"):
            key, source = key[6:], "lbl42"
        if len(parts) < 4:
            continue
        if key in icons:
            raise SystemExit(f"{key} has names twice")
        if source == "lucide":
            if key not in nodes:
                raise SystemExit(f"{key} is not in Lucide {version}")
            paths = [element_path(tag, attrs) for tag, attrs in nodes[key]]
        else:
            paths = own[key]
        icons[key] = {"id": key, "categories": [], "en": parts[1], "ru": parts[2],
                      "keywords": [k.strip() for k in parts[3].split(",") if k.strip()], "paths": paths, "source": source}
    for current, parts in rows:
        key = parts[0].removeprefix("lbl42:")
        if key not in icons:
            raise SystemExit(f"{key} has no names anywhere")
        if key not in order:
            order.append(key)
        if current not in icons[key]["categories"]:
            icons[key]["categories"].append(current)
    data = {
        "note": f"Line pictograms on a 24-unit grid. Lucide {version} (ISC licence, https://lucide.dev) plus icons drawn for LBL42; built by scripts/build-icons.py.",
        "categories": categories,
        "icons": [icons[k] for k in order],
    }
    with open(out, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, separators=(",", ":"))
        f.write("\n")
    print(f"{len(order)} icons in {len(categories)} sets, {os.path.getsize(out) // 1024} KB")


if __name__ == "__main__":
    main()
