#!/usr/bin/env python3
"""Writes word97-shapes.doc: a minimal Word 97 binary document with WordArt, fills, preset shapes, arrowhead sizes,
linked text boxes and embedded OLE objects.

Assembled from [MS-CFB], [MS-DOC], [MS-ODRAW] and [MS-OLEDS] structures. The main document's drawing holds: a
WordArt plain-text shape (type 136) with its text and font as complex properties (gtextUNICODE, gtextFont), a size
(gtextSize) and bold set; a rectangle with a pattern fill (fillType 1) whose 2 x 2 pattern BLIP has one dark cell of
four, red on blue; a triangle, a five-pointed star and a right block arrow; a line with a small start and a large
end arrowhead (lineStart/EndArrowWidth/Length); and two text boxes linked into one story (lTxid 0x00010000 and
0x00010001) that the break descriptors (PlcfTxbxBkd) split between them. Two embedded OLE objects (sprmCFOle2,
sprmCPicLocation) in EMBED fields keep their previews in the ObjectPool storage: one an OLE presentation stream
(\\x02OlePres000) holding a green 2 x 2 DIB, the other a METAFILEPICT header and WMF (\\x03META).

Usage: python3 make-word97-shapes.py output.doc
"""
import struct
import sys
import zlib


def png(pixels):
    height, width = len(pixels), len(pixels[0])
    raw = b"".join(b"\x00" + b"".join(bytes(p) for p in row) for row in pixels)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


TEXT_FC = 0x400
CHPX_PN = 4

main = (
    "WordArt\x08 and pattern\x08 here.\r"
    "Shapes\x08\x08\x08 and line\x08.\r"
    "Linked\x08\x08 boxes.\r"
    "Object \x13 EMBED Paint.Picture \x14\x01\x15 shown.\r"
    "Meta \x13 EMBED Package \x14\x01\x15 too.\r"
    "End\r"
)
textboxes = "First box\rSecond box\r" + "\r"
text = main + textboxes + "\r"
ccp_text, ccp_txbx = len(main), len(textboxes)
anchors = [i for i, c in enumerate(main) if c == "\x08"]
objects = [i for i, c in enumerate(main) if c == "\x01"]
OBJECT_IDS = [1001, 1002]


def record(ver, inst, kind, body):
    return struct.pack("<HHI", (inst << 4) | ver, kind, len(body)) + body


def container(kind, *children, inst=0):
    return record(0xF, inst, kind, b"".join(children))


def opt(*props, complex_data=()):
    """Simple properties, then complex ones (id with fComplex, value = data length) and their data in order."""
    table = b"".join(struct.pack("<HI", pid, value) for pid, value in props)
    table += b"".join(struct.pack("<HI", pid | 0x8000, len(data)) for pid, data in complex_data)
    return record(3, len(props) + len(complex_data), 0xF00B, table + b"".join(d for _, d in complex_data))


def fsp(kind, spid, flags):
    return record(2, kind, 0xF00A, struct.pack("<II", spid, flags))


def shape(kind, spid, flags, *extra):
    return container(0xF004, fsp(kind, spid, flags), *extra, record(0, 0, 0xF011, bytes(4)))


def patriarch(spid):
    return container(0xF004, record(1, 0, 0xF009, bytes(16)), fsp(0, spid, 0x5))


def utf16z(s):
    return (s + "\0").encode("utf-16-le")


HAVE = 0xA00  # fHaveAnchor, fHaveSpt
# The pattern: one dark cell of four.
pattern = png([[(0, 0, 0), (255, 255, 255)], [(255, 255, 255), (255, 255, 255)]])
blip = record(0, 0x6E0, 0xF01E, bytes(16) + b"\xff" + pattern)
fbse = record(2, 6, 0xF007, bytes([6, 6]) + bytes(16) + struct.pack("<HIIIBBBB", 0xFF, len(blip), 1, 0, 0, 0, 0, 0) + blip)
dgg = container(0xF000, record(0, 0, 0xF006, struct.pack("<IIII", 2050, 1, 9, 1)), container(0xF001, fbse, inst=1))
main_shapes = container(
    0xF003,
    patriarch(1024),
    # WordArt: "Hello Art" in Arial, 20 points, bold (with its use bit), red.
    shape(136, 1025, HAVE, opt((0x00C3, 20 << 16), (0x00FF, 0x00200020), (0x0181, 0x0000FF),
                               complex_data=[(0x00C0, utf16z("Hello Art")), (0x00C5, utf16z("Arial"))])),
    # Pattern fill: red foreground, blue background, pattern BLIP 1.
    shape(1, 1026, HAVE, opt((0x0180, 1), (0x0181, 0x0000FF), (0x0183, 0xFF0000), (0x4186, 1))),
    shape(5, 1027, HAVE, opt((0x0181, 0x00FF00))),
    shape(12, 1028, HAVE, opt((0x0181, 0x00FFFF))),
    shape(13, 1029, HAVE, opt((0x0181, 0xFF0000))),
    # Line: small triangle at the start, large stealth arrowhead at the end.
    shape(20, 1030, HAVE, opt((0x01CB, 12700), (0x01D0, 1), (0x01D1, 2), (0x01D2, 0), (0x01D3, 0),
                              (0x01D4, 2), (0x01D5, 2))),
    # Two text boxes linked into the first text box story.
    shape(202, 1031, HAVE, opt((0x0080, 0x00010000))),
    shape(202, 1032, HAVE, opt((0x0080, 0x00010001))),
)
main_drawing = container(0xF002, record(0, 1, 0xF008, struct.pack("<II", 9, 1032)), main_shapes)
dgg_info = dgg + b"\x00" + main_drawing


def fspa(spid, rect, wr=3):
    return struct.pack("<iiiiiHi", spid, *rect, (2 << 1) | (2 << 3) | (wr << 5), 0)


def cps(values):
    return b"".join(struct.pack("<I", v) for v in values)


spa_mom = cps(anchors + [ccp_text]) + b"".join([
    fspa(1025, (0, 0, 2880, 1440)),
    fspa(1026, (3000, 0, 4440, 1440)),
    fspa(1027, (0, 1600, 1440, 3040)),
    fspa(1028, (1600, 1600, 3040, 3040)),
    fspa(1029, (3200, 1600, 4640, 2320)),
    fspa(1030, (0, 3200, 2880, 3200)),
    fspa(1031, (0, 3400, 2880, 4120), 2),
    fspa(1032, (3000, 3400, 5880, 4120), 2),
])

# WordDocument stream: FIB, text (one compressed piece), one CHPX FKP. At least 4096 bytes.
word = bytearray(0x1200)
struct.pack_into("<HHHHHH", word, 0, 0xA5EC, 0x00C1, 0, 0x0409, 0, 0x0004 | 0x0200)
struct.pack_into("<H", word, 32, 14)  # csw
lw = 34 + 28
struct.pack_into("<H", word, lw, 22)  # cslw
for offset, value in [(12, ccp_text), (36, ccp_txbx)]:
    struct.pack_into("<I", word, lw + 2 + offset, value)
fc_lcb = lw + 2 + 88
struct.pack_into("<H", word, fc_lcb, 93)
pairs = fc_lcb + 2
word[TEXT_FC:TEXT_FC + len(text)] = text.encode("latin-1")


def object_chpx(object_id):
    # sprmCFSpec, sprmCFOle2, sprmCPicLocation.
    return bytes([0x55, 0x08, 0x01, 0x0A, 0x08, 0x01, 0x03, 0x6A]) + struct.pack("<I", object_id)


runs = [(0, None)]
for cp, object_id in zip(objects, OBJECT_IDS):
    runs += [(cp, object_chpx(object_id)), (cp + 1, None)]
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

plc = cps([0, len(text)]) + struct.pack("<HIH", 0, (TEXT_FC * 2) | 0x40000000, 0)
clx = b"\x02" + struct.pack("<I", len(plc)) + plc
second = textboxes.index("Second")
structures = {
    33: clx,
    12: struct.pack("<III", TEXT_FC, TEXT_FC + len(text), CHPX_PN),
    40: spa_mom,
    50: dgg_info,
    # One story (two linked boxes, first shape 1031) and the final empty one.
    56: cps([0, ccp_txbx - 1, ccp_txbx]) + struct.pack("<iiHiii", 2, 0, 0, 0, 1031, 0) + bytes(22),
    # Break descriptors: the story's first box ends before "Second"; then the final story.
    57: cps([0, second, ccp_txbx - 1, ccp_txbx]) + struct.pack("<hhH", 0, 0, 0) * 2 + struct.pack("<hhH", 1, 0, 0),
}
table = b""
for index, content in structures.items():
    struct.pack_into("<II", word, pairs + index * 8, len(table), len(content))
    table += content

# The OLE objects' previews.
dib = struct.pack("<IiiHHIIiiII", 40, 2, 2, 1, 24, 0, 16, 2835, 2835, 0, 0) + (bytes([0, 255, 0] * 2) + b"\0\0") * 2
olepres = struct.pack("<IIIIIIIIII", 0xFFFFFFFF, 8, 4, 1, 0xFFFFFFFF, 2, 0, 2540, 1270, len(dib)) + dib
wmf_records = struct.pack("<IHhh", 5, 0x020B, 0, 0) + struct.pack("<IHhh", 5, 0x020C, 500, 1000) + struct.pack("<IH", 3, 0)
wmf = struct.pack("<HHHIHIH", 1, 9, 0x0300, (18 + len(wmf_records)) // 2, 0, 5, 0) + wmf_records
meta = struct.pack("<hhhH", 8, 1270, 2540, 0) + wmf


def compound(root):
    """A version 3 compound file from a tree of (name, bytes) streams and (name, [children]) storages: streams of
    4096 bytes or more in regular sectors, smaller ones in the mini stream."""
    sector = 512
    entries = []  # name, kind, child, right, content

    def add(name, value):
        index = len(entries)
        entries.append([name, 1 if isinstance(value, list) else 2, 0xFFFFFFFF, 0xFFFFFFFF, value])
        if isinstance(value, list):
            children = [add(n, v) for n, v in value]
            entries[index][2] = children[0] if children else 0xFFFFFFFF
            for a, b in zip(children, children[1:]):
                entries[a][3] = b
        return index

    entries.append(["Root Entry", 5, 0xFFFFFFFF, 0xFFFFFFFF, None])
    children = [add(n, v) for n, v in root]
    entries[0][2] = children[0]
    for a, b in zip(children, children[1:]):
        entries[a][3] = b

    mini = bytearray()
    minifat = []
    sectors = []
    fat = [0xFFFFFFFD, 0xFFFFFFFE]  # sector 0: FAT; sector 1: MiniFAT

    def place(content):
        start = 2 + len(sectors)
        count = max(1, -(-len(content) // sector))
        for i in range(count):
            sectors.append(content[i * sector:(i + 1) * sector].ljust(sector, b"\0"))
            fat.append(start + i + 1 if i + 1 < count else 0xFFFFFFFE)
        return start

    starts = {}
    for i, e in enumerate(entries):
        if e[1] != 2:
            continue
        content = e[4]
        if len(content) >= 4096:
            starts[i] = place(content)
        else:
            start = len(mini) // 64
            count = max(1, -(-len(content) // 64))
            minifat += [start + k + 1 if k + 1 < count else 0xFFFFFFFE for k in range(count)]
            mini += content + bytes(-len(content) % 64)
            starts[i] = start
    mini_start = place(bytes(mini))

    def entry(i):
        name, kind, child, right, content = entries[i]
        encoded = (name + "\0").encode("utf-16-le")
        raw = encoded.ljust(64, b"\0") + struct.pack("<HBB", len(encoded), kind, 1)
        raw += struct.pack("<III", 0xFFFFFFFF, right, child) + bytes(16) + bytes(4) + bytes(16)
        if kind == 5:
            start, size = mini_start, len(mini)
        elif kind == 2:
            start, size = starts[i], len(content)
        else:
            start, size = 0, 0
        return raw + struct.pack("<III", start, size, 0)

    directory = b"".join(entry(i) for i in range(len(entries)))
    directory += bytes(-len(directory) % sector)
    dir_start = place(directory)
    assert len(fat) <= 128 and len(minifat) <= 128
    fat_sector = b"".join(struct.pack("<I", v) for v in fat).ljust(sector, b"\xff")
    minifat_sector = b"".join(struct.pack("<I", v) for v in minifat).ljust(sector, b"\xff")
    header = bytearray(512)
    header[0:8] = bytes.fromhex("D0CF11E0A1B11AE1")
    struct.pack_into("<HHHHH", header, 24, 0x3E, 3, 0xFFFE, 9, 6)
    struct.pack_into("<IIIIIIIII", header, 40, 0, 1, dir_start, 0, 4096, 1, 1, 0xFFFFFFFE, 0)
    header[76:76 + 436] = struct.pack("<I", 0) + b"\xff" * 432
    return bytes(header) + fat_sector + minifat_sector + b"".join(sectors)


doc = compound([
    ("WordDocument", bytes(word)),
    ("1Table", table),
    ("ObjectPool", [
        ("_1001", [("\x02OlePres000", olepres)]),
        ("_1002", [("\x03META", meta)]),
    ]),
])
with open(sys.argv[1], "wb") as out:
    out.write(doc)
