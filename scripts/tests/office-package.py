"""Independent checks on Office containers used by check-office-interop.mjs."""
from base64 import b64decode
from hashlib import sha256
from io import BytesIO
from pathlib import PurePosixPath
from posixpath import normpath
import sys
from xml.dom import minidom
from xml.etree import ElementTree as ET
from zipfile import ZipFile

OPAQUE = "Metadata/extension.bin"
ICON = "Metadata/swatch.png"
ICON_BYTES = b64decode("iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAAD0lEQVR4nGN8H6fIwMAAAAgCAXDmdv9wAAAAAElFTkSuQmCC")
ICON_RELS = "Metadata/_rels/extension.bin.rels"
MARKER = bytes([0, 79, 70, 70, 52, 50, 255])
OOXML_RELS = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"


def picture_digest(path):
    slide = PurePosixPath("ppt/slides/slide1.xml")
    with ZipFile(path) as package:
        rels = ET.fromstring(package.read(str(slide.parent / "_rels" / (slide.name + ".rels"))))
        targets = {rel.attrib["Id"]: rel.attrib["Target"] for rel in rels}
        doc = ET.fromstring(package.read(str(slide)))
        blip = doc.find(".//{*}pic/{*}blipFill/{*}blip")
        if blip is None:
            raise ValueError("Slide lost its embedded picture")
        target = targets[blip.attrib[OOXML_RELS + "embed"]]
        media = target.lstrip("/") if target.startswith("/") else normpath(slide.parent / target)
        return sha256(package.read(media)).digest()


CONTENT_TYPE = "application/x-off42-interop"
RELATION = "urn:off42:interop-fixture"
MANIFEST = "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"


def register(data, name, path=OPAQUE, mime=CONTENT_TYPE):
    doc = minidom.parseString(data)
    root = doc.documentElement
    if name == "[Content_Types].xml":
        kind, attrs = "Override", {"PartName": "/" + path, "ContentType": mime}
    elif name == "_rels/.rels":
        kind, attrs = "Relationship", {"Id": "vendor42", "Type": RELATION, "Target": OPAQUE}
    else:
        kind, attrs = "file-entry", {"full-path": path, "media-type": mime}
    prefix = root.prefix + ":" if root.prefix else ""
    node = doc.createElementNS(root.namespaceURI, prefix + kind)
    for key, value in attrs.items():
        if kind == "file-entry":
            node.setAttributeNS(MANIFEST, "manifest:" + key, value)
            node.setAttribute("xmlns:manifest", MANIFEST)
        else:
            node.setAttribute(key, value)
    root.appendChild(node)
    return doc.toxml(encoding="utf-8")


def add_opaque(path):
    buffer = BytesIO()
    with ZipFile(path) as source, ZipFile(buffer, "w") as dest:
        for entry in source.infolist():
            data = source.read(entry)
            if entry.filename in ("[Content_Types].xml", "_rels/.rels", "META-INF/manifest.xml"):
                data = register(data, entry.filename)
                if entry.filename != "_rels/.rels":
                    data = register(data, entry.filename, ICON, "image/png")
            dest.writestr(entry, data)
        dest.writestr(OPAQUE, MARKER)
        dest.writestr(ICON, ICON_BYTES)
        if "[Content_Types].xml" in source.namelist():
            dest.writestr(ICON_RELS, b'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="picture1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="swatch.png"/></Relationships>')
    with open(path, "wb") as stream:
        stream.write(buffer.getvalue())


def check_opaque(path):
    with ZipFile(path) as archive:
        assert archive.read(OPAQUE) == MARKER
        assert archive.read(ICON) == ICON_BYTES
        assert len(set(archive.namelist())) == len(archive.namelist())
        if "mimetype" in archive.namelist():
            manifest = ET.fromstring(archive.read("META-INF/manifest.xml"))
            entries = [e for e in manifest if e.get("{%s}full-path" % MANIFEST) == OPAQUE]
            assert len(entries) == 1 and entries[0].get("{%s}media-type" % MANIFEST) == CONTENT_TYPE
        else:
            assert ET.fromstring(archive.read(ICON_RELS))[0].get("Target") == "swatch.png"
            types = ET.fromstring(archive.read("[Content_Types].xml"))
            assert sum(e.get("PartName") == "/" + OPAQUE and e.get("ContentType") == CONTENT_TYPE for e in types) == 1
            rels = ET.fromstring(archive.read("_rels/.rels"))
            assert sum(e.get("Type") == RELATION and e.get("Target") == OPAQUE for e in rels) == 1


command, path, *rest = sys.argv[1:]
if command == "add-opaque":
    add_opaque(path)
elif command == "check-opaque":
    check_opaque(path)
elif command == "check-picture":
    assert picture_digest(path) == picture_digest(rest[0]), "Slide picture bytes changed"
else:
    raise ValueError(command)
