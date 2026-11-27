"""Independent checks on Office containers used by check-office-interop.mjs."""
from hashlib import sha256
from pathlib import PurePosixPath
from posixpath import normpath
import sys
from xml.etree import ElementTree as ET
from zipfile import ZipFile

OPAQUE = "Metadata/extension.bin"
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


command, path, *rest = sys.argv[1:]
if command == "add-opaque":
    with ZipFile(path, "a") as archive:
        archive.writestr(OPAQUE, MARKER)
elif command == "check-opaque":
    with ZipFile(path) as archive:
        assert archive.read(OPAQUE) == MARKER
elif command == "check-picture":
    assert picture_digest(path) == picture_digest(rest[0]), "Slide picture bytes changed"
else:
    raise ValueError(command)
