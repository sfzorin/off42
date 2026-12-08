#!/usr/bin/env python3
"""Writes sections-orientation.docx and word97-sections.doc: three sections, portrait, landscape and portrait.

The DOCX (WordprocessingML written by hand): section 1 is A4 portrait with its own header, first-page header and
PAGE field in the footer; section 2 is A4 landscape (w:orient="landscape") in two columns with its own header,
next-page break and page numbers starting again at 1; section 3 is A4 portrait starting on an odd
page and has no header references, so it takes section 2's header and section 1's footer, as Word does.

The Word 97 file (assembled from [MS-CFB] and [MS-DOC] structures like make-word97-layout.py): the same three
pages in PlcfSed with SEPXs giving page size, orientation (sprmSBOrientation), break kind (sprmSBkc) and page-number
restart (sprmSFPgnRestart, sprmSPgnStart).

Usage: python3 make-section-fixtures.py output-directory
"""
import os
import struct
import sys
import zipfile

W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"


def para(text, section=""):
    props = f"<w:pPr>{section}</w:pPr>" if section else ""
    return f'<w:p>{props}<w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>'


def write_docx(path):
    portrait = '<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:left="1440" w:right="1440" w:top="1440" w:bottom="1440" w:header="720" w:footer="720" w:gutter="0"/>'
    landscape = '<w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:left="1080" w:right="1080" w:top="1440" w:bottom="1440" w:header="720" w:footer="720" w:gutter="0"/>'
    first = (f'<w:sectPr><w:headerReference w:type="default" r:id="rIdH1"/><w:headerReference w:type="first" r:id="rIdH1F"/>'
             f'<w:footerReference w:type="default" r:id="rIdF1"/>{portrait}<w:titlePg/></w:sectPr>')
    second = (f'<w:sectPr><w:headerReference w:type="default" r:id="rIdH2"/><w:type w:val="nextPage"/>{landscape}'
              f'<w:pgNumType w:start="1"/><w:cols w:num="2" w:space="567"/></w:sectPr>')
    third = f'<w:sectPr><w:type w:val="oddPage"/>{portrait}</w:sectPr>'
    body = (para("Portrait section one.") + para("End of the first section.", first)
            + para("Landscape section two.") + para("End of the second section.", second)
            + para("Portrait section three.") + third)
    document = f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{R}"><w:body>{body}</w:body></w:document>'

    def story(root, text, field=False):
        run = f'<w:r><w:t xml:space="preserve">{text}</w:t></w:r>'
        if field:
            run += '<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple>'
        return f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} xmlns:w="{W}" xmlns:r="{R}"><w:p>{run}</w:p></w:{root}>'

    parts = {
        "word/document.xml": document,
        "word/header1.xml": story("hdr", "Portrait header"),
        "word/header2.xml": story("hdr", "Title page header"),
        "word/header3.xml": story("hdr", "Landscape header"),
        "word/footer1.xml": story("ftr", "Page ", True),
        "word/_rels/document.xml.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rIdH1" Type="{R}/header" Target="header1.xml"/>'
            f'<Relationship Id="rIdH1F" Type="{R}/header" Target="header2.xml"/>'
            f'<Relationship Id="rIdH2" Type="{R}/header" Target="header3.xml"/>'
            f'<Relationship Id="rIdF1" Type="{R}/footer" Target="footer1.xml"/></Relationships>'),
        "_rels/.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>'),
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
            + "".join(f'<Override PartName="/word/{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{k}+xml"/>'
                      for n, k in [("header1", "header"), ("header2", "header"), ("header3", "header"), ("footer1", "footer")])
            + "</Types>"),
    }
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name in ["[Content_Types].xml", "_rels/.rels", "word/document.xml", "word/_rels/document.xml.rels",
                     "word/header1.xml", "word/header2.xml", "word/header3.xml", "word/footer1.xml"]:
            info = zipfile.ZipInfo(name, date_time=(2026, 12, 8, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, parts[name])


TEXT_FC = 0x400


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




def write_doc(path):
    main = "Portrait section one.\x0cLandscape section two.\x0cPortrait section three.\r"
    text = main
    ends = [i + 1 for i, c in enumerate(main) if c == "\x0c"] + [len(main)]
    paragraphs = []
    start = 0
    for i, c in enumerate(main):
        if c in "\r\x0c":
            paragraphs.append((start, i + 1, None))
            start = i + 1
    first_pn = -(-(TEXT_FC + len(text)) // 512) + 1
    # At least 4096 bytes, so that the stream lives in regular sectors rather than the mini stream.
    word = bytearray(max((first_pn + 1) * 512, 4608))
    struct.pack_into("<HHHHHH", word, 0, 0xA5EC, 0x00C1, 0, 0x0409, 0, 0x0004 | 0x0200)
    struct.pack_into("<H", word, 32, 14)  # csw
    lw = 34 + 28
    struct.pack_into("<H", word, lw, 22)  # cslw
    struct.pack_into("<I", word, lw + 2 + 12, len(main))
    fc_lcb = lw + 2 + 88
    struct.pack_into("<H", word, fc_lcb, 93)
    pairs = fc_lcb + 2
    word[TEXT_FC:TEXT_FC + len(text)] = text.encode("latin-1")
    word[first_pn * 512:(first_pn + 1) * 512] = fkp(paragraphs)

    def sprm(code, value, size=2):
        return struct.pack("<H", code) + value.to_bytes(size, "little")

    a4 = sprm(0xB01F, 11906) + sprm(0xB020, 16838) + sprm(0xB021, 1440) + sprm(0xB022, 1440)
    seps = [
        a4,
        sprm(0x3009, 2, 1) + sprm(0x301D, 2, 1) + sprm(0xB01F, 16838) + sprm(0xB020, 11906) + sprm(0xB021, 1080)
        + sprm(0xB022, 1080) + sprm(0x3011, 1, 1) + sprm(0x501C, 1) + sprm(0x500B, 1) + sprm(0x900C, 567),
        sprm(0x3009, 4, 1) + a4,
    ]
    sepx_fcs = []
    at = 0x200
    for sep in seps:
        sepx_fcs.append(at)
        word[at:at + 2 + len(sep)] = struct.pack("<h", len(sep)) + sep
        at += (2 + len(sep) + 1) & ~1
    assert at < TEXT_FC

    def cps(values):
        return b"".join(struct.pack("<I", v) for v in values)

    plc = cps([0, len(text)]) + struct.pack("<HIH", 0, (TEXT_FC * 2) | 0x40000000, 0)
    structures = {
        33: b"\x02" + struct.pack("<I", len(plc)) + plc,
        13: cps([TEXT_FC, TEXT_FC + len(text)]) + struct.pack("<I", first_pn),
        6: cps([0] + ends) + b"".join(struct.pack("<hIhI", 0, fc, 0, 0) for fc in sepx_fcs),
        31: bytes(32),
    }
    table = b""
    for index, content in structures.items():
        struct.pack_into("<II", word, pairs + index * 8, len(table), len(content))
        table += content
    with open(path, "wb") as out:
        out.write(compound([("WordDocument", bytes(word))], [("1Table", table)]))


directory = sys.argv[1]
write_docx(os.path.join(directory, "sections-orientation.docx"))
write_doc(os.path.join(directory, "word97-sections.doc"))
