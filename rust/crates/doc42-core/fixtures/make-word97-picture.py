#!/usr/bin/env python3
"""Writes word97-picture.doc: a minimal Word 97 binary document for the DOC42 .doc reader tests.

macOS textutil writes .doc files without pictures or hyperlink fields, so this fixture is assembled
directly from [MS-CFB] and [MS-DOC] structures: an inline PNG (PICF + OfficeArt FBSE/BLIP in the Data
stream), a HYPERLINK field, a line break, a page break, a compressed (cp1252) and a Unicode piece, and
CHPX runs with bold, italic and the special-character/picture-location sprms.

Usage: python3 make-word97-picture.py output.doc
"""
import struct
import sys
import zlib


def png(width, height):
    raw = b"".join(b"\x00" + bytes([0, 128, 255] * width) for _ in range(height))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


TEXT_FC = 0x400
UNICODE_FC = 0x600
CHPX_PN = 4

piece1 = 'Picture:\r\x01\rSee \x13HYPERLINK "https://example.com/doc"\x14site\x15 now\x0bnext line\r'
piece2 = "\x0cПосле разрыва\r"  # "После разрыва"
ccp = len(piece1) + len(piece2)

# WordDocument stream: FIB, text, one CHPX FKP.
word = bytearray(0x1200)
fib_flags = 0x0004 | 0x0200  # fComplex, fWhichTblStm (1Table)
struct.pack_into("<HHHHHH", word, 0, 0xA5EC, 0x00C1, 0, 0x0409, 0, fib_flags)
struct.pack_into("<H", word, 32, 14)  # csw
lw = 34 + 28
struct.pack_into("<H", word, lw, 22)  # cslw
struct.pack_into("<I", word, lw + 2 + 12, ccp)  # ccpText
fc_lcb = lw + 2 + 88
struct.pack_into("<H", word, fc_lcb, 93)
pairs = fc_lcb + 2
word[TEXT_FC:TEXT_FC + len(piece1)] = piece1.encode("latin-1")
word[UNICODE_FC:UNICODE_FC + 2 * len(piece2)] = piece2.encode("utf-16-le")

pic = TEXT_FC + piece1.index("\x01")
site = TEXT_FC + piece1.index("site")
piece1_end = TEXT_FC + len(piece1)
piece2_end = UNICODE_FC + 2 * len(piece2)
special = bytes([0x55, 0x08, 0x01, 0x03, 0x6A, 0, 0, 0, 0])  # sprmCFSpec 1, sprmCPicLocation 0
bold = bytes([0x35, 0x08, 0x01])
italic = bytes([0x36, 0x08, 0x01])
runs = [
    (TEXT_FC, None),
    (pic, special),
    (pic + 1, None),
    (site, bold),
    (site + 4, None),
    (piece1_end, None),
    (UNICODE_FC, italic),
]
fkp = bytearray(512)
boundaries = [r[0] for r in runs] + [piece2_end]
for i, fc in enumerate(boundaries):
    struct.pack_into("<I", fkp, i * 4, fc)
rgb = len(boundaries) * 4
end = 511
for i, (_, grpprl) in enumerate(runs):
    if grpprl is None:
        continue
    end -= 1 + len(grpprl)
    end &= ~1
    fkp[end] = len(grpprl)
    fkp[end + 1:end + 1 + len(grpprl)] = grpprl
    fkp[rgb + i] = end // 2
fkp[511] = len(runs)
word[CHPX_PN * 512:CHPX_PN * 512 + 512] = fkp

# 1Table stream: Clx (piece table) and the CHPX bin table.
plc = struct.pack("<III", 0, len(piece1), ccp)
plc += struct.pack("<HIH", 0, (TEXT_FC * 2) | 0x40000000, 0)
plc += struct.pack("<HIH", 0, UNICODE_FC, 0)
clx = b"\x02" + struct.pack("<I", len(plc)) + plc
bte = struct.pack("<III", TEXT_FC, piece2_end, CHPX_PN)
table = clx + bte
struct.pack_into("<II", word, pairs + 33 * 8, 0, len(clx))  # fcClx, lcbClx
struct.pack_into("<II", word, pairs + 12 * 8, len(clx), len(bte))  # fcPlcfBteChpx

# Data stream: PICF followed by OfficeArtInlineSpContainer (empty SpContainer, FBSE with a PNG BLIP).
image = png(4, 3)
blip = struct.pack("<HHI", 0x6E0 << 4, 0xF01E, 17 + len(image)) + bytes(16) + b"\xff" + image
fbse_body = bytes([6, 6]) + bytes(16) + struct.pack("<HIIIBBBB", 0xFF, len(blip), 1, 0, 0, 0, 0, 0) + blip
fbse = struct.pack("<HHI", (6 << 4) | 2, 0xF007, len(fbse_body)) + fbse_body
sp = struct.pack("<HHI", 0x000F, 0xF004, 0)
picf = bytearray(68)
struct.pack_into("<IHh", picf, 0, 68 + len(sp) + len(fbse), 68, 0x64)
struct.pack_into("<hhHH", picf, 28, 1440, 1080, 1000, 1000)
data = bytes(picf) + sp + fbse


def compound(big, small):
    """A version 3 compound file: big streams in regular sectors, small ones in the mini stream."""
    sector = 512
    mini = bytearray()
    small_starts = []
    for _, content in small:
        small_starts.append(len(mini) // 64)
        mini += content + bytes(-len(content) % 64)
    sectors = []  # list of bytes per sector after the fixed first three (FAT, directory, MiniFAT)
    fat = [0xFFFFFFFD, 0xFFFFFFFE, 0xFFFFFFFE]

    def place(content):
        start = 3 + len(sectors)
        count = max(1, -(-len(content) // sector))
        for i in range(count):
            sectors.append(content[i * sector:(i + 1) * sector].ljust(sector, b"\0"))
            fat.append(start + i + 1 if i + 1 < count else 0xFFFFFFFE)
        return start

    big_starts = [place(content) for _, content in big]
    mini_start = place(bytes(mini))
    fat_sector = b"".join(struct.pack("<I", v) for v in fat).ljust(sector, b"\xff")
    minifat = []
    for (_, content), start in zip(small, small_starts):
        count = max(1, -(-len(content) // 64))
        minifat += [start + i + 1 if i + 1 < count else 0xFFFFFFFE for i in range(count)]
    minifat_sector = b"".join(struct.pack("<I", v) for v in minifat).ljust(sector, b"\xff")

    def entry(name, kind, child, right, start, size):
        encoded = (name + "\0").encode("utf-16-le")
        raw = encoded.ljust(64, b"\0") + struct.pack("<HBB", len(encoded), kind, 1)
        raw += struct.pack("<III", 0xFFFFFFFF, right, child) + bytes(16) + bytes(4) + bytes(16)
        return raw + struct.pack("<III", start, size, 0)

    names = [n for n, _ in big] + [n for n, _ in small]
    starts = big_starts + small_starts
    sizes = [len(c) for _, c in big] + [len(c) for _, c in small]
    directory = entry("Root Entry", 5, 1, 0xFFFFFFFF, mini_start, len(mini))
    for i, (name, start, size) in enumerate(zip(names, starts, sizes)):
        right = i + 2 if i + 1 < len(names) else 0xFFFFFFFF
        directory += entry(name, 2, 0xFFFFFFFF, right, start, size)
    directory = directory.ljust(sector, b"\0")
    assert len(directory) == sector
    header = bytearray(512)
    header[0:8] = bytes.fromhex("D0CF11E0A1B11AE1")
    struct.pack_into("<HHHHH", header, 24, 0x3E, 3, 0xFFFE, 9, 6)
    struct.pack_into("<IIIIIIIII", header, 40, 0, 1, 1, 0, 4096, 2, 1, 0xFFFFFFFE, 0)
    header[76:76 + 436] = struct.pack("<I", 0) + b"\xff" * 432
    return bytes(header) + fat_sector + directory + minifat_sector + b"".join(sectors)


doc = compound([("WordDocument", bytes(word))], [("1Table", table), ("Data", data)])
with open(sys.argv[1], "wb") as out:
    out.write(doc)
