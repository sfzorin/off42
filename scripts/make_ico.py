#!/usr/bin/env python3
"""Packs PNG files (16, 32, 48, 256 px…) into one Windows .ico. Usage: make_ico.py out.ico a.png [b.png …]"""
import struct
import sys


def size(data):
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise SystemExit("not a PNG")
    return struct.unpack(">II", data[16:24])


def main():
    out, files = sys.argv[1], sys.argv[2:]
    images = [open(f, "rb").read() for f in files]
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, body = b"", b""
    for data in images:
        w, h = size(data)
        entries += struct.pack("<BBBBHHII", w % 256, h % 256, 0, 0, 1, 32, len(data), offset + len(body))
        body += data
    with open(out, "wb") as f:
        f.write(header + entries + body)


if __name__ == "__main__":
    main()
