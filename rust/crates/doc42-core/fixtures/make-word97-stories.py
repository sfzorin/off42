#!/usr/bin/env python3
"""Writes word97-stories.doc: a minimal Word 97 binary document with every subdocument the DOC42 .doc reader reads.

Assembled from [MS-CFB] and [MS-DOC] structures (macOS textutil writes none of these): a footnote and an
endnote (PlcffndRef/Txt, PlcfendRef/Txt), a header with a PAGE field and a footer (PlcfHdd), a comment with an
author, initials and a bookmarked range (PlcfandRef/Txt, GrpXstAtnOwners, SttbfAtnBkmk, PlcfAtnBkf/Bkl), a text
box anchored to a drawn object (PlcftxbxTxt, PlcSpaMom) and two inline metafile pictures: an EMF BLIP
(deflate-compressed) and a WMF BLIP (uncompressed, without a placeable header), each in a PICF in the Data stream.

Usage: python3 make-word97-stories.py output.doc
"""
import struct
import sys
import zlib

TEXT_FC = 0x400
CHPX_PN = 4

main = (
    "Body with note\x02 and endnote\x02 here.\r"
    "Commented text\x05 end.\r"
    "Anchor\x08 paragraph.\r"
    "\x01\r"
    "\x01\r"
    "Last\r"
)
footnotes = "\x02 Foot text\r" + "\r"
header = "Head \x13 PAGE \x141\x15\r"
footer = "Foot line\r"
headers = header + footer + "\r"
comments = "\x05Reviewer note\r" + "\r"
endnotes = "\x02 End text\r" + "\r"
textboxes = "Box text\r" + "\r"
stories = [main, footnotes, headers, comments, endnotes, textboxes]
text = "".join(stories) + "\r"
ccp_text, ccp_ftn, ccp_hdd, ccp_atn, ccp_edn, ccp_txbx = (len(s) for s in stories)

note_ref = main.index("\x02")
endnote_ref = main.index("\x02", note_ref + 1)
comment_ref = main.index("\x05")
comment_start = main.index("Commented")
anchor = main.index("\x08")
emf_char = main.index("\x01")
wmf_char = main.index("\x01", emf_char + 1)

# Data stream: two PICFs, each followed by an empty SpContainer and an FBSE holding a metafile BLIP.
emf = bytearray(88)
struct.pack_into("<II4i4iIIIIHHIIIii ii", emf, 0, 1, 88, 0, 0, 99, 49, 0, 0, 2540, 1270,
                 0x464D4520, 0x10000, 108, 2, 1, 0, 0, 0, 0, 1920, 1080, 508, 286)
emf = bytes(emf) + struct.pack("<IIIII", 14, 20, 0, 16, 20)
wmf_records = struct.pack("<IHhh", 5, 0x020B, 0, 0) + struct.pack("<IHhh", 5, 0x020C, 500, 1000) + struct.pack("<IH", 3, 0)
wmf = struct.pack("<HHHIHIH", 1, 9, 0x0300, (18 + len(wmf_records)) // 2, 0, 5, 0) + wmf_records


def metafile_blip(kind, inst, payload, compressed, bounds, emu):
    saved = zlib.compress(payload) if compressed else payload
    header = struct.pack("<I4i2iIBB", len(payload), *bounds, *emu, len(saved), 0 if compressed else 0xFE, 0xFE)
    body = bytes(16) + header + saved
    return struct.pack("<HHI", inst << 4, kind, len(body)) + body


def picture(blip, goal):
    fbse_body = bytes([2, 2]) + bytes(16) + struct.pack("<HIIIBBBB", 0xFF, len(blip), 1, 0, 0, 0, 0, 0) + blip
    fbse = struct.pack("<HHI", (2 << 4) | 2, 0xF007, len(fbse_body)) + fbse_body
    sp = struct.pack("<HHI", 0x000F, 0xF004, 0)
    picf = bytearray(68)
    struct.pack_into("<IHh", picf, 0, 68 + len(sp) + len(fbse), 68, 0x64)
    struct.pack_into("<hhHH", picf, 28, goal[0], goal[1], 1000, 1000)
    return bytes(picf) + sp + fbse


emf_picture = picture(metafile_blip(0xF01A, 0x3D4, emf, True, (0, 0, 100, 50), (1828800, 914400)), (2880, 1440))
wmf_picture = picture(metafile_blip(0xF01B, 0x216, wmf, False, (0, 0, 1000, 500), (914400, 457200)), (1440, 720))
data = emf_picture + wmf_picture
wmf_at = len(emf_picture)

# WordDocument stream: FIB, text (one compressed piece), one CHPX FKP.
word = bytearray(0x1200)
struct.pack_into("<HHHHHH", word, 0, 0xA5EC, 0x00C1, 0, 0x0409, 0, 0x0004 | 0x0200)
struct.pack_into("<H", word, 32, 14)  # csw
lw = 34 + 28
struct.pack_into("<H", word, lw, 22)  # cslw
for offset, value in [(12, ccp_text), (16, ccp_ftn), (20, ccp_hdd), (28, ccp_atn), (32, ccp_edn), (36, ccp_txbx)]:
    struct.pack_into("<I", word, lw + 2 + offset, value)
fc_lcb = lw + 2 + 88
struct.pack_into("<H", word, fc_lcb, 93)
pairs = fc_lcb + 2
word[TEXT_FC:TEXT_FC + len(text)] = text.encode("latin-1")

special = bytes([0x55, 0x08, 0x01])
runs = [
    (0, None),
    (emf_char, special + bytes([0x03, 0x6A]) + struct.pack("<I", 0)),
    (emf_char + 1, None),
    (wmf_char, special + bytes([0x03, 0x6A]) + struct.pack("<I", wmf_at)),
    (wmf_char + 1, None),
]
fkp = bytearray(512)
boundaries = [TEXT_FC + r[0] for r in runs] + [TEXT_FC + len(text)]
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


def cps(values):
    return b"".join(struct.pack("<I", v) for v in values)


def xst(s):
    return struct.pack("<H", len(s)) + s.encode("utf-16-le")


plc = cps([0, len(text)]) + struct.pack("<HIH", 0, (TEXT_FC * 2) | 0x40000000, 0)
clx = b"\x02" + struct.pack("<I", len(plc)) + plc
lh, lf = len(header), len(footer)
structures = {
    33: clx,
    12: struct.pack("<III", TEXT_FC, TEXT_FC + len(text), CHPX_PN),
    2: cps([note_ref, ccp_text]) + struct.pack("<h", 1),  # PlcffndRef: auto-numbered
    3: cps([0, ccp_ftn - 1, ccp_ftn]),
    46: cps([endnote_ref, ccp_text]) + struct.pack("<h", 1),
    47: cps([0, ccp_edn - 1, ccp_edn]),
    11: cps([0] * 8 + [lh, lh, lh + lf, lh + lf, lh + lf, lh + lf + 1]),  # PlcfHdd: odd header 7, odd footer 9
    4: cps([comment_ref, ccp_text]) + xst("AB").ljust(20, b"\0") + struct.pack("<hHHi", 0, 0, 0, 7),
    5: cps([0, ccp_atn - 1, ccp_atn]),
    36: xst("Alice"),
    37: struct.pack("<HHH", 0xFFFF, 1, 10) + struct.pack("<H", 0) + struct.pack("<HII", 0, 7, 0),
    42: cps([comment_start, ccp_text]) + struct.pack("<HH", 0, 0),
    43: cps([comment_ref, ccp_text]),
    56: cps([0, ccp_txbx - 1, ccp_txbx]) + struct.pack("<iiHiii", 1, 0, 0, 0, 1025, 0) + struct.pack("<iiHiii", 0, 0, 0, 0, 0, 0),
    40: cps([anchor, ccp_text]) + struct.pack("<iiiiiHi", 1025, 0, 0, 2880, 1440, 0, 1),
}
table = b""
for index, content in structures.items():
    struct.pack_into("<II", word, pairs + index * 8, len(table), len(content))
    table += content


def compound(big, small):
    """A version 3 compound file: big streams in regular sectors, small ones in the mini stream."""
    sector = 512
    mini = bytearray()
    small_starts = []
    for _, content in small:
        small_starts.append(len(mini) // 64)
        mini += content + bytes(-len(content) % 64)
    sectors = []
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
    assert len(fat) <= 128 and len(minifat) <= 128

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
