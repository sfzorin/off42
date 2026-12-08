#!/usr/bin/env python3
"""Writes word97-layout.doc: a Word 97 binary document with the layout details the DOC42 .doc reader keeps.

Assembled from [MS-CFB] and [MS-DOC] structures: two sections (PlcfSed; the first with sprmSFTitlePage), each
section's even, odd and first-page headers and footers in PlcfHdd (the second section has only an odd header and
takes the rest from the first; the even footer's PAGE and NUMPAGES fields have `\\* roman` and `\\* ALPHABETIC` number
formats), the DOP's fFacingPages, DATE/TIME fields in the body and in a footer, and a table
whose first row repeats (sprmTTableHeader) in PAPX FKPs.

Usage: python3 make-word97-layout.py output.doc
"""
import struct
import sys

TEXT_FC = 0x400
FILLER = "Cell text that makes each row several lines tall, so that the table runs over more than one page. " * 3

rows = "".join(f"Row {r} {FILLER}\x07{r * 7}\x07\x07" for r in range(1, 31))
main = (
    "Printed \x13 DATE \x14old\x15 at \x13 TIME \x1400:00\x15.\r"
    + "Name\x07Value\x07\x07" + rows
    + "Section one ends here.\x0c"
    + "Section two text.\r"
)
section_end = main.index("\x0c") + 1
stories = [
    "Even head\r", "Odd head\r", "Even foot \x13 PAGE \\* roman \x14ii\x15 of \x13 NUMPAGES \\* ALPHABETIC \x14C\x15\r", "Page \x13 PAGE \x141\x15\r",
    "First head\r", "First foot \x13 DATE \x14x\x15\r",
    "", "Second head\r", "", "", "", "",
]
headers = "".join(stories) + "\r"
text = main + headers + "\r"
ccp_text, ccp_hdd = len(main), len(headers)

# Paragraph properties: table cells (sprmPFInTable), row ends (and sprmPFTtp; the first also sprmTTableHeader).
IN_TABLE = bytes([0x16, 0x24, 0x01])
ROW_END = IN_TABLE + bytes([0x17, 0x24, 0x01])
paragraphs = []
start = 0
in_table = False
for i, c in enumerate(main):
    if c in "\r\x07\x0c":
        segment = main[start:i + 1]
        if c == "\x07":
            row_end = segment == "\x07"
            grpprl = ROW_END + (bytes([0x04, 0x34, 0x01]) if row_end and not in_table else b"") if row_end else IN_TABLE
            if row_end:
                in_table = True
        else:
            grpprl = None
        paragraphs.append((start, i + 1, grpprl))
        start = i + 1
paragraphs.append((len(main), len(text), None))


def fkp(entries):
    page = bytearray(512)
    for i, (frm, _, _) in enumerate(entries):
        struct.pack_into("<I", page, i * 4, TEXT_FC + frm)
    struct.pack_into("<I", page, len(entries) * 4, TEXT_FC + entries[-1][1])
    bx = (len(entries) + 1) * 4
    end = 511
    for i, (_, _, grpprl) in enumerate(entries):
        if grpprl is None:
            continue
        body = struct.pack("<H", 0) + grpprl
        papx = bytes([(len(body) + 1) // 2]) + body if len(body) % 2 else bytes([0, len(body) // 2]) + body
        end = (end - len(papx)) & ~1
        page[end:end + len(papx)] = papx
        page[bx + i * 13] = end // 2
    assert end > bx + len(entries) * 13, "FKP entries overlap their properties"
    page[511] = len(entries)
    return bytes(page)


chunks = [paragraphs[i:i + 16] for i in range(0, len(paragraphs), 16)]
first_pn = -(-(TEXT_FC + len(text)) // 512) + 1
word = bytearray((first_pn + len(chunks)) * 512)
struct.pack_into("<HHHHHH", word, 0, 0xA5EC, 0x00C1, 0, 0x0409, 0, 0x0004 | 0x0200)
struct.pack_into("<H", word, 32, 14)  # csw
lw = 34 + 28
struct.pack_into("<H", word, lw, 22)  # cslw
for offset, value in [(12, ccp_text), (20, ccp_hdd)]:
    struct.pack_into("<I", word, lw + 2 + offset, value)
fc_lcb = lw + 2 + 88
struct.pack_into("<H", word, fc_lcb, 93)
pairs = fc_lcb + 2
word[TEXT_FC:TEXT_FC + len(text)] = text.encode("latin-1")
for n, chunk in enumerate(chunks):
    word[(first_pn + n) * 512:(first_pn + n + 1) * 512] = fkp(chunk)
# The first section's SEPX (after the FIB): a title page, A4 paper.
SEPX_FC = 0x300
sepx = bytes([0x0A, 0x30, 0x01]) + struct.pack("<HH", 0xB01F, 11906) + struct.pack("<HH", 0xB020, 16838)
word[SEPX_FC:SEPX_FC + 2 + len(sepx)] = struct.pack("<h", len(sepx)) + sepx


def cps(values):
    return b"".join(struct.pack("<I", v) for v in values)


hdd = [0] * 7
position = 0
for story in stories:
    position += len(story)
    hdd.append(position)
hdd.append(position + 1)
plc = cps([0, len(text)]) + struct.pack("<HIH", 0, (TEXT_FC * 2) | 0x40000000, 0)
structures = {
    33: b"\x02" + struct.pack("<I", len(plc)) + plc,
    13: cps([TEXT_FC + chunk[0][0] for chunk in chunks] + [TEXT_FC + len(text)]) + b"".join(struct.pack("<I", first_pn + n) for n in range(len(chunks))),
    6: cps([0, section_end, ccp_text]) + struct.pack("<hIhI", 0, SEPX_FC, 0, 0) + struct.pack("<hIhI", 0, 0xFFFFFFFF, 0, 0),
    11: cps(hdd),
    31: bytes([0x01, 0x00]) + bytes(30),  # DOP: fFacingPages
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
