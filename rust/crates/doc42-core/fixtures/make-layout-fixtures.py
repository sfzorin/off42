#!/usr/bin/env python3
"""Writes layout-features.odt, layout-features.rtf and layout-features.docx: documents with first-page and even-page headers, a floating
cropped picture with square wrapping, a table whose first row repeats, DATE/TIME and document fields, list formats
(ODT) and drawn shapes (a rectangle, a line and a text box). Run from this folder: python3 make-layout-fixtures.py"""
import struct, zlib, zipfile

def png(width, height):
    # Left half red, right half blue.
    rows = b"".join(b"\x00" + b"".join((b"\xc8\x00\x00" if x < width // 2 else b"\x00\x00\xc8") for x in range(width)) for _ in range(height))
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")

PICTURE = png(40, 20)
FILLER = "Body text that fills the page so the document runs over several pages and shows every header. " * 6

ODT_NS = ('xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" '
          'xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" '
          'xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" '
          'xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink"')

def odt():
    styles = f'''<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles {ODT_NS} office:version="1.3"><office:styles/><office:automatic-styles>
<style:page-layout style:name="pm1"><style:page-layout-properties fo:page-width="21cm" fo:page-height="29.7cm" fo:margin-left="2cm" fo:margin-right="2cm" fo:margin-top="2cm" fo:margin-bottom="2cm"/></style:page-layout>
</office:automatic-styles><office:master-styles><style:master-page style:name="Standard" style:page-layout-name="pm1">
<style:header><text:p>Odd header</text:p></style:header>
<style:header-left><text:p>Even header</text:p></style:header-left>
<style:header-first><text:p>First header</text:p></style:header-first>
<style:footer><text:p>Page <text:page-number text:select-page="current">1</text:page-number></text:p></style:footer>
<style:footer-left><text:p>Even page <text:page-number text:select-page="current">2</text:page-number></text:p></style:footer-left>
<style:footer-first><text:p>First footer</text:p></style:footer-first>
</style:master-page></office:master-styles></office:document-styles>'''
    content = f'''<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {ODT_NS} office:version="1.3"><office:automatic-styles>
<style:style style:name="fr1" style:family="graphic"><style:graphic-properties style:wrap="parallel" style:horizontal-rel="paragraph" style:vertical-rel="paragraph" fo:clip="rect(0cm, 0cm, 0cm, 0.3528cm)"/></style:style>
<style:style style:name="gr1" style:family="graphic"><style:graphic-properties style:wrap="run-through" style:run-through="foreground" draw:fill="solid" draw:fill-color="#00ff00" draw:stroke="solid" svg:stroke-color="#000000" svg:stroke-width="0.05cm"/></style:style>
<style:style style:name="gr2" style:family="graphic"><style:graphic-properties style:wrap="run-through" style:run-through="background" draw:stroke="solid" svg:stroke-color="#ff0000" svg:stroke-width="0.1cm"/></style:style>
<style:style style:name="gr3" style:family="graphic"><style:graphic-properties style:wrap="none" draw:fill="none" draw:stroke="solid" svg:stroke-color="#0000ff" svg:stroke-width="0.035cm"/></style:style>
<text:list-style style:name="L1">
<text:list-level-style-number text:level="1" style:num-prefix="(" style:num-suffix=")" style:num-format="a" text:start-value="3"/>
<text:list-level-style-number text:level="2" style:num-suffix="." style:num-format="I" text:display-levels="2"/>
</text:list-style>
</office:automatic-styles><office:body><office:text>
<text:p>Printed on <text:date>1 Jan 2000</text:date> at <text:time>00:00</text:time> from <text:file-name>x.odt</text:file-name>.</text:p>
<text:list text:style-name="L1"><text:list-item><text:p>Third item</text:p></text:list-item>
<text:list-item><text:p>Fourth item</text:p><text:list><text:list-item><text:p>Nested one</text:p></text:list-item><text:list-item><text:p>Nested two</text:p></text:list-item></text:list></text:list-item></text:list>
<text:p><draw:frame draw:style-name="fr1" text:anchor-type="paragraph" svg:x="5cm" svg:y="0.5cm" svg:width="4cm" svg:height="2cm"><draw:image xlink:href="Pictures/picture.png" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/></draw:frame>{FILLER}</text:p>
<text:p><draw:rect draw:style-name="gr1" text:anchor-type="paragraph" svg:x="1cm" svg:y="0cm" svg:width="3cm" svg:height="1cm"/><draw:line draw:style-name="gr2" text:anchor-type="paragraph" svg:x1="0cm" svg:y1="2cm" svg:x2="6cm" svg:y2="0cm"/>Shapes are anchored here.</text:p>
<text:p><draw:frame draw:style-name="gr3" text:anchor-type="paragraph" svg:x="0cm" svg:y="0cm" svg:width="6cm" svg:height="2cm"><draw:text-box><text:p>Text in a box</text:p></draw:text-box></draw:frame>After the text box.</text:p>
<table:table><table:table-column/><table:table-column/><table:table-header-rows><table:table-row><table:table-cell><text:p>Name</text:p></table:table-cell><table:table-cell><text:p>Value</text:p></table:table-cell></table:table-row></table:table-header-rows>
{''.join(f'<table:table-row><table:table-cell><text:p>Row {r}</text:p></table:table-cell><table:table-cell><text:p>{r * 7}</text:p></table:table-cell></table:table-row>' for r in range(1, 81))}
</table:table>
<text:p>{FILLER}</text:p><text:p>{FILLER}</text:p><text:p>{FILLER}</text:p>
</office:text></office:body></office:document-content>'''
    with zipfile.ZipFile("layout-features.odt", "w") as z:
        z.writestr(zipfile.ZipInfo("mimetype"), "application/vnd.oasis.opendocument.text")
        z.writestr("META-INF/manifest.xml", '<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="Pictures/picture.png" manifest:media-type="image/png"/></manifest:manifest>', zipfile.ZIP_DEFLATED)
        z.writestr("content.xml", content, zipfile.ZIP_DEFLATED)
        z.writestr("styles.xml", styles, zipfile.ZIP_DEFLATED)
        z.writestr("Pictures/picture.png", PICTURE)

def rtf():
    """The same document as Word writes RTF: \\titlepg/\\facingp headers, a list table, {\\shp} drawings and \\trhdr."""
    picture = PICTURE.hex()
    def shape(left, top, right, bottom, wrap, props, extra=""):
        sp = "".join(f"{{\\sp{{\\sn {k}}}{{\\sv {v}}}}}" for k, v in props)
        return (f"{{\\shp{{\\*\\shpinst\\shpleft{left}\\shptop{top}\\shpright{right}\\shpbottom{bottom}\\shpfhdr0\\shpbxcolumn"
                f"\\shpbxignore\\shpbypara\\shpbyignore\\shpwr{wrap}\\shpwrk0\\shpfblwtxt0\\shpz0\\shplid1025{sp}{extra}}}"
                f"{{\\shprslt fallback}}}}")
    floating = shape(2835, 283, 5103, 1417, 2, [("shapeType", 75), ("cropFromLeft", 21845),
                     ("pib", f"{{\\pict\\pngblip\\picw40\\pich20\\picwgoal3402\\pichgoal1134 {picture}}}")])
    rect = shape(567, 0, 2268, 567, 3, [("shapeType", 1), ("fillColor", 65280), ("lineColor", 0), ("lineWidth", 12700)])
    line = shape(0, 0, 3402, 1134, 3, [("shapeType", 20), ("fFilled", 0), ("lineColor", 255), ("lineWidth", 38100), ("fFlipV", 1), ("fBehindDocument", 1)])
    box = shape(0, 0, 3402, 1134, 1, [("shapeType", 202), ("fFilled", 0), ("lineColor", 16711680)], "{\\shptxt Text in a box\\par}")
    rows = "".join(f"\\trowd\\cellx4000\\cellx8000 \\pard\\intbl Row {r}\\cell \\pard\\intbl {r * 7}\\cell \\row\n" for r in range(1, 81))
    body = f"""{{\\rtf1\\ansi\\deff0{{\\fonttbl{{\\f0\\froman Times New Roman;}}}}{{\\colortbl;\\red0\\green0\\blue0;}}
{{\\*\\listtable{{\\list\\listtemplateid7{{\\listlevel\\levelnfc4\\levelstartat3{{\\leveltext\\'03(\\'00);}}{{\\levelnumbers\\'02;}}}}{{\\listlevel\\levelnfc1\\levelstartat1{{\\leveltext\\'04\\'00.\\'01.;}}{{\\levelnumbers\\'01\\'03;}}}}\\listid7}}}}
{{\\*\\listoverridetable{{\\listoverride\\listid7\\listoverridecount0\\ls1}}}}
\\paperw11906\\paperh16838\\margl1134\\margr1134\\margt1134\\margb1134\\titlepg\\facingp
{{\\headerr \\pard Odd header\\par}}{{\\headerl \\pard Even header\\par}}{{\\headerf \\pard First header\\par}}
{{\\footerr \\pard Page {{\\field{{\\*\\fldinst PAGE}}{{\\fldrslt 1}}}}\\par}}{{\\footerl \\pard Even page {{\\field{{\\*\\fldinst PAGE}}{{\\fldrslt 2}}}}\\par}}{{\\footerf \\pard First footer\\par}}
\\pard Printed on {{\\field{{\\*\\fldinst DATE \\\\@ "d MMMM yyyy"}}{{\\fldrslt 1 Jan 2000}}}} at {{\\field{{\\*\\fldinst TIME \\\\@ "HH:mm"}}{{\\fldrslt 00:00}}}} from {{\\field{{\\*\\fldinst FILENAME}}{{\\fldrslt x.rtf}}}}.\\par
\\pard\\ls1\\ilvl0 Third item\\par
\\pard\\ls1\\ilvl0 Fourth item\\par
\\pard\\ls1\\ilvl1 Nested one\\par
\\pard\\ls1\\ilvl1 Nested two\\par
\\pard {floating}{FILLER}\\par
\\pard {rect}{line}Shapes are anchored here.\\par
\\pard {box}After the text box.\\par
\\trowd\\trhdr\\cellx4000\\cellx8000 \\pard\\intbl Name\\cell \\pard\\intbl Value\\cell \\row
{rows}\\pard {FILLER}\\par
\\pard {FILLER}\\par
\\pard {FILLER}\\par
}}"""
    with open("layout-features.rtf", "w") as f:
        f.write(body)


W_NS = ('xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
        'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
        'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
        'xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" '
        'xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" '
        'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" '
        'xmlns:v="urn:schemas-microsoft-com:vml" mc:Ignorable="wps"')

def docx():
    """The same document as Word writes it: first/even header references with titlePg and evenAndOddHeaders,
    an anchored cropped picture, wps shapes inside mc:AlternateContent, complex and simple fields, tblHeader."""
    def run(text):
        return f'<w:r><w:t xml:space="preserve">{text}</w:t></w:r>'
    def para(content, props=""):
        return f'<w:p>{"<w:pPr>" + props + "</w:pPr>" if props else ""}{content}</w:p>'
    def anchor(x, y, cx, cy, wrap, behind, graphic, doc_id):
        return (f'<wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="25165{doc_id}" '
                f'behindDoc="{behind}" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>'
                f'<wp:positionH relativeFrom="column"><wp:posOffset>{x * 635}</wp:posOffset></wp:positionH>'
                f'<wp:positionV relativeFrom="paragraph"><wp:posOffset>{y * 635}</wp:posOffset></wp:positionV>'
                f'<wp:extent cx="{cx * 635}" cy="{cy * 635}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>{wrap}'
                f'<wp:docPr id="{doc_id}" name="Drawing {doc_id}"/><wp:cNvGraphicFramePr/>{graphic}</wp:anchor>')
    picture = ('<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic>'
               '<pic:nvPicPr><pic:cNvPr id="0" name="picture.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>'
               '<a:blip r:embed="rIdPicture"/><a:srcRect l="33333"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>'
               '<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1440000" cy="720000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>'
               '</pic:pic></a:graphicData></a:graphic>')
    def shape(geometry, fill, line, flip="", text=""):
        return ('<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp>'
                f'<wps:cNvSpPr/><wps:spPr><a:xfrm{flip}><a:off x="0" y="0"/><a:ext cx="1080000" cy="360000"/></a:xfrm>'
                f'<a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom>{fill}{line}</wps:spPr>{text}<wps:bodyPr/></wps:wsp>'
                '</a:graphicData></a:graphic>')
    def alternate(drawing):
        return (f'<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing>{drawing}</w:drawing></mc:Choice>'
                '<mc:Fallback><w:pict><v:rect style="width:85pt;height:28pt"/></w:pict></mc:Fallback></mc:AlternateContent></w:r>')
    solid = lambda c: f'<a:solidFill><a:srgbClr val="{c}"/></a:solidFill>'
    rect = alternate(anchor(567, 0, 1701, 567, '<wp:wrapNone/>', 0,
                            shape("rect", solid("00FF00"), f'<a:ln w="12700">{solid("000000")}</a:ln>'), 2))
    line = alternate(anchor(0, 0, 3402, 1134, '<wp:wrapNone/>', 1,
                            shape("line", "<a:noFill/>", f'<a:ln w="38100">{solid("FF0000")}</a:ln>', ' flipV="1"'), 3))
    box = alternate(anchor(0, 0, 3402, 1134, '<wp:wrapTopAndBottom/>', 0,
                           shape("rect", "<a:noFill/>", f'<a:ln w="12700">{solid("0000FF")}</a:ln>', "",
                                 f'<wps:txbx><w:txbxContent>{para(run("Text in a box"))}</w:txbxContent></wps:txbx>'), 4))
    square = '<wp:wrapSquare wrapText="bothSides"/>'
    floating = f'<w:r><w:drawing>{anchor(2835, 283, 2268, 1134, square, 0, picture, 1)}</w:drawing></w:r>'
    def complex_field(instruction, cached):
        return (f'<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instruction} </w:instrText></w:r>'
                f'<w:r><w:fldChar w:fldCharType="separate"/></w:r>{run(cached)}<w:r><w:fldChar w:fldCharType="end"/></w:r>')
    numbered = lambda level, text: para(run(text), f'<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="1"/></w:numPr>')
    cell = lambda text: f'<w:tc>{para(run(text))}</w:tc>'
    rows = "".join(f'<w:tr>{cell(f"Row {r}")}{cell(str(r * 7))}</w:tr>' for r in range(1, 81))
    body = (para(run("Printed on ") + complex_field('DATE \\@ "d MMMM yyyy"', "1 January 2000") + run(" at ")
                 + '<w:fldSimple w:instr=" TIME \\@ &quot;HH:mm&quot; "><w:r><w:t>00:00</w:t></w:r></w:fldSimple>' + run(" from ")
                 + '<w:fldSimple w:instr=" FILENAME "><w:r><w:t>x.docx</w:t></w:r></w:fldSimple>' + run("."))
            + numbered(0, "Third item") + numbered(0, "Fourth item") + numbered(1, "Nested one") + numbered(1, "Nested two")
            + para(floating + run(FILLER))
            + para(rect + line + run("Shapes are anchored here."))
            + para(box + run("After the text box."))
            + '<w:tbl><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>'
            + f'<w:tr><w:trPr><w:tblHeader/></w:trPr>{cell("Name")}{cell("Value")}</w:tr>{rows}</w:tbl>'
            + para(run(FILLER)) + para(run(FILLER)) + para(run(FILLER))
            + '<w:sectPr><w:headerReference w:type="even" r:id="rIdH2"/><w:headerReference w:type="default" r:id="rIdH1"/>'
              '<w:footerReference w:type="even" r:id="rIdF2"/><w:footerReference w:type="default" r:id="rIdF1"/>'
              '<w:headerReference w:type="first" r:id="rIdH3"/><w:footerReference w:type="first" r:id="rIdF3"/>'
              '<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567" w:gutter="0"/>'
              '<w:cols w:space="708"/><w:titlePg/></w:sectPr>')
    document = f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W_NS}><w:body>{body}</w:body></w:document>'
    W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
    def part(root, content):
        return f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{root} {W}>{content}</w:{root}>'
    page = '<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple>'
    parts = {
        "word/header1.xml": part("hdr", para(run("Odd header"))),
        "word/header2.xml": part("hdr", para(run("Even header"))),
        "word/header3.xml": part("hdr", para(run("First header"))),
        "word/footer1.xml": part("ftr", para(run("Page ") + page)),
        "word/footer2.xml": part("ftr", para(run("Even page ") + page)),
        "word/footer3.xml": part("ftr", para(run("First footer"))),
    }
    numbering = part("numbering",
        '<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="3"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="(%1)"/></w:lvl>'
        '<w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1.%2."/></w:lvl></w:abstractNum>'
        '<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>')
    settings = part("settings", '<w:zoom w:percent="100"/><w:defaultTabStop w:val="708"/><w:evenAndOddHeaders/>')
    R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    rels = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            + "".join(f'<Relationship Id="rId{k}{n}" Type="{R}/{"header" if k == "H" else "footer"}" Target="{"header" if k == "H" else "footer"}{n}.xml"/>' for k in "HF" for n in (1, 2, 3))
            + f'<Relationship Id="rIdPicture" Type="{R}/image" Target="media/picture.png"/>'
            + f'<Relationship Id="rIdNumbering" Type="{R}/numbering" Target="numbering.xml"/>'
            + f'<Relationship Id="rIdSettings" Type="{R}/settings" Target="settings.xml"/></Relationships>')
    ML = "application/vnd.openxmlformats-officedocument.wordprocessingml"
    types = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
             '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
             '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>'
             f'<Override PartName="/word/document.xml" ContentType="{ML}.document.main+xml"/>'
             f'<Override PartName="/word/numbering.xml" ContentType="{ML}.numbering+xml"/>'
             f'<Override PartName="/word/settings.xml" ContentType="{ML}.settings+xml"/>'
             + "".join(f'<Override PartName="/word/{k}{n}.xml" ContentType="{ML}.{k}+xml"/>' for k in ("header", "footer") for n in (1, 2, 3))
             + '</Types>')
    with zipfile.ZipFile("layout-features.docx", "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", types)
        z.writestr("_rels/.rels", '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        z.writestr("word/document.xml", document)
        z.writestr("word/_rels/document.xml.rels", rels)
        z.writestr("word/numbering.xml", numbering)
        z.writestr("word/settings.xml", settings)
        z.writestr("word/media/picture.png", PICTURE)
        for name, content in parts.items():
            z.writestr(name, content)

if __name__ == "__main__":
    odt()
    rtf()
    docx()
