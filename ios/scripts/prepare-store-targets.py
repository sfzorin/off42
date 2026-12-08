#!/usr/bin/env python3
"""Generate each editor's Info.plist before XcodeGen reads the project."""
from pathlib import Path
import plistlib

IOS = Path(__file__).resolve().parents[1]
TEMPLATE = plistlib.loads((IOS / "OFF42/Info.plist").read_bytes())
# These names refer to the file associations declared by the combined app.
EDITIONS = {
    "DOC42": (["documents"], ["Word document", "OpenDocument text", "Rich text", "Word 97 document", "EPUB book",
                         "Markdown", "HTML", "Plain text", "Source code"]),
    "XLS42": (["spreadsheets"], ["Excel workbook", "OpenDocument spreadsheet", "CSV"]),
    "PPT42": (["presentations"], ["PowerPoint presentation", "OpenDocument presentation"]),
    "PDF42": (["pdf"], ["PDF"]),
    "IMG42": (["images"], ["Raster image"]),
    "SCN42": (["pdf"], ["PDF"]),
    "LBL42": (["labels"], []),
}


def main():
    output = IOS / "build/editions"
    output.mkdir(parents=True, exist_ok=True)
    for app, (sections, formats) in EDITIONS.items():
        info = dict(TEMPLATE, CFBundleDisplayName=app, OFF42Sections=sections)
        # A separate store record owns each export questionnaire.
        info.pop("ITSAppUsesNonExemptEncryption", None)
        types = [dict(item, CFBundleTypeRole="Editor") for item in TEMPLATE["CFBundleDocumentTypes"]
                 if item["CFBundleTypeName"] in formats]
        if len(types) != len(formats):
            raise ValueError(f"{app}: file associations changed in OFF42/Info.plist")
        if app == "XLS42":
            workbook = next(item for item in types if item["CFBundleTypeName"] == "Excel workbook")
            old_type = "com.microsoft.excel.xls"
            workbook["LSItemContentTypes"] = [t for t in workbook["LSItemContentTypes"] if t != old_type]
            types.append(dict(workbook, CFBundleTypeName="Legacy XLS workbook", CFBundleTypeRole="Viewer",
                              LSItemContentTypes=[old_type]))
        ids = {identifier for item in types for identifier in item["LSItemContentTypes"]}
        imports = [item for item in TEMPLATE["UTImportedTypeDeclarations"] if item["UTTypeIdentifier"] in ids]
        for key, entries in [("CFBundleDocumentTypes", types), ("UTImportedTypeDeclarations", imports)]:
            if entries:
                info[key] = entries
            else:
                info.pop(key)
        if app == "SCN42":
            info["NSCameraUsageDescription"] = "Scan paper documents into a PDF on this device."
        (output / f"{app}.plist").write_bytes(plistlib.dumps(info, sort_keys=False))


if __name__ == "__main__":
    main()
