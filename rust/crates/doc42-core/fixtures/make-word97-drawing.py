#!/usr/bin/env python3
"""Writes word97-drawing.doc: a minimal Word 97 binary document with floating pictures and drawn shapes.

Assembled from [MS-CFB], [MS-DOC] and [MS-ODRAW] structures: the OfficeArt content of the table stream (DggInfo)
with a drawing group whose BLIP store holds one PNG, delay-loaded from the WordDocument stream (FBSE foDelay), a
main-document drawing and a header drawing; the shape anchors of the main document (PlcSpaMom) and the header
(PlcSpaHdr). The main document has a cropped floating PNG (square wrap, measured from the page), a rectangle with a
gradient fill and a dashed green outline (in front of the text), an ellipse without fill (top-and-bottom wrap,
measured from the margins), a flipped line with a stealth and a triangle arrowhead (behind the text), a text box
whose text has a bold run (lTxid, PlcftxbxTxt), and a group holding a rectangle; the header has a green ellipse.

Usage: python3 make-word97-drawing.py output.doc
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
CHPX_PN = 4
BLIP_FC = 0xA00

main = (
    "Floating picture\x08 anchors here.\r"
    "Shapes\x08\x08\x08 anchor here.\r"
    "Text box\x08 and group\x08 anchor.\r"
    "End\r"
)
header = "Header\x08 text\r"
headers = header + "\r"
textboxes = "Bold box text\r" + "\r"
text = main + headers + textboxes + "\r"
ccp_text, ccp_hdd, ccp_txbx = len(main), len(headers), len(textboxes)

anchors = [i for i, c in enumerate(main) if c == "\x08"]
header_anchor = header.index("\x08")
bold_cp = ccp_text + ccp_hdd + textboxes.index("Bold")


def record(ver, inst, kind, body):
    return struct.pack("<HHI", (inst << 4) | ver, kind, len(body)) + body


def container(kind, *children, inst=0):
    return record(0xF, inst, kind, b"".join(children))


def opt(*props):
    return record(3, len(props), 0xF00B, b"".join(struct.pack("<HI", pid, value) for pid, value in props))


def fsp(kind, spid, flags):
    return record(2, kind, 0xF00A, struct.pack("<II", spid, flags))


def shape(kind, spid, flags, *extra):
    return container(0xF004, fsp(kind, spid, flags), *extra, record(0, 0, 0xF011, bytes(4)))


def patriarch(spid):
    return container(0xF004, record(1, 0, 0xF009, bytes(16)), fsp(0, spid, 0x5))


HAVE = 0xA00  # fHaveAnchor, fHaveSpt
image = png(4, 3)
blip = record(0, 0x6E0, 0xF01E, bytes(16) + b"\xff" + image)
fbse = record(2, 6, 0xF007, bytes([6, 6]) + bytes(16) + struct.pack("<HIIIBBBB", 0xFF, len(blip), 1, BLIP_FC, 0, 0, 0, 0))
dgg = container(0xF000, record(0, 0, 0xF006, struct.pack("<IIII", 2050, 1, 8, 2)), container(0xF001, fbse, inst=1))
main_shapes = container(
    0xF003,
    patriarch(1024),
    # Picture frame: BLIP 1, an eighth cut from the left.
    shape(75, 1025, HAVE, opt((0x4104, 1), (0x0102, 0x2000))),
    # Rectangle: red to blue gradient (fillShadeScale, 90 degrees, focus 100), green 2-point dashed outline.
    shape(1, 1026, HAVE, opt((0x0180, 7), (0x0181, 0x0000FF), (0x0183, 0xFF0000), (0x018B, 90 << 16), (0x018C, 100),
                             (0x01C0, 0x008000), (0x01CB, 25400), (0x01CE, 6))),
    # Ellipse without fill (fUsefFilled set, fFilled clear), black outline.
    shape(3, 1027, HAVE, opt((0x01BF, 0x00100000), (0x01C0, 0))),
    # Line, flipped vertically, 1 point, stealth start and triangle end.
    shape(20, 1028, HAVE | 0x80, opt((0x01CB, 12700), (0x01D0, 2), (0x01D1, 1))),
    # Text box: the first text box story, light yellow.
    shape(202, 1029, HAVE, opt((0x0080, 0x00010000), (0x0181, 0xCCFFFF))),
    # A group (coordinates 0..1000) holding a rectangle in its top-right quarter.
    container(
        0xF003,
        container(0xF004, record(1, 0, 0xF009, struct.pack("<iiii", 0, 0, 1000, 1000)), fsp(0, 1030, HAVE | 0x1)),
        shape(1, 1031, HAVE | 0x2, record(0, 0, 0xF00F, struct.pack("<iiii", 500, 0, 1000, 500))),
    ),
)
main_drawing = container(0xF002, record(0, 1, 0xF008, struct.pack("<II", 7, 1031)), main_shapes)
header_drawing = container(
    0xF002,
    record(0, 2, 0xF008, struct.pack("<II", 2, 2049)),
    container(0xF003, patriarch(2048), shape(3, 2049, HAVE, opt((0x0181, 0x00FF00)))),
)
dgg_info = dgg + b"\x00" + main_drawing + b"\x01" + header_drawing


def flags(bx, by, wr, below=False):
    return (bx << 1) | (by << 3) | (wr << 5) | (0x4000 if below else 0)


def fspa(spid, rect, f, txbx=0):
    return struct.pack("<iiiiiHi", spid, *rect, f, txbx)


def cps(values):
    return b"".join(struct.pack("<I", v) for v in values)


spa_mom = cps(anchors[:1] + anchors[1:4] + anchors[4:6] + [ccp_text]) + b"".join([
    fspa(1025, (1440, 2160, 2880, 3240), flags(1, 1, 2)),
    fspa(1026, (360, 120, 3240, 1560), flags(2, 2, 3)),
    fspa(1027, (720, 0, 2160, 1080), flags(0, 0, 1)),
    fspa(1028, (0, 240, 2880, 960), flags(2, 2, 3, below=True)),
    fspa(1029, (4320, 0, 7200, 1440), flags(2, 2, 2), 1),
    fspa(1030, (2880, 0, 4880, 1000), flags(2, 2, 3)),
])
spa_hdr = cps([header_anchor, ccp_hdd]) + fspa(2049, (0, 0, 720, 720), flags(1, 1, 3))

# WordDocument stream: FIB, text (one compressed piece), one CHPX FKP, the delay-loaded BLIP.
# At least 4096 bytes: smaller streams belong in the mini stream.
word = bytearray(max(0x1200, BLIP_FC + len(blip)))
struct.pack_into("<HHHHHH", word, 0, 0xA5EC, 0x00C1, 0, 0x0409, 0, 0x0004 | 0x0200)
struct.pack_into("<H", word, 32, 14)  # csw
lw = 34 + 28
struct.pack_into("<H", word, lw, 22)  # cslw
for offset, value in [(12, ccp_text), (20, ccp_hdd), (36, ccp_txbx)]:
    struct.pack_into("<I", word, lw + 2 + offset, value)
fc_lcb = lw + 2 + 88
struct.pack_into("<H", word, fc_lcb, 93)
pairs = fc_lcb + 2
word[TEXT_FC:TEXT_FC + len(text)] = text.encode("latin-1")
word[BLIP_FC:BLIP_FC + len(blip)] = blip

runs = [(0, None), (bold_cp, bytes([0x35, 0x08, 0x01])), (bold_cp + 4, None)]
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
lh = len(header)
structures = {
    33: clx,
    12: struct.pack("<III", TEXT_FC, TEXT_FC + len(text), CHPX_PN),
    11: cps([0] * 8 + [lh] * 5 + [lh + 1]),  # PlcfHdd: the odd header (story 7)
    40: spa_mom,
    41: spa_hdr,
    50: dgg_info,
    56: cps([0, ccp_txbx - 1, ccp_txbx]) + struct.pack("<iiHiii", 1, 0, 0, 0, 1029, 0) + bytes(22),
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


doc = compound([("WordDocument", bytes(word))], [("1Table", table)])
with open(sys.argv[1], "wb") as out:
    out.write(doc)
