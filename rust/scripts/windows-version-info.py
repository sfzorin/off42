"""Append Windows file properties using the executable's Cargo package metadata."""
import json
from email.utils import parseaddr
from pathlib import Path
import subprocess
import sys


def append_version_info(package_name, rc_path):
    manifest = Path(__file__).resolve().parents[1] / "Cargo.toml"
    metadata = subprocess.check_output([
        "cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1",
        "--manifest-path", str(manifest),
    ])
    package = next(p for p in json.loads(metadata)["packages"] if p["name"] == package_name)
    author, email = parseaddr(package["authors"][0])
    version = package["version"]
    major, minor, patch = (int(part) for part in version.split("-", 1)[0].split("."))
    with rc_path.open("a", encoding="utf-8") as rc:
        rc.write(f'''\n1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "{author}"
      VALUE "Comments", "{email}"
      VALUE "FileDescription", "{package_name.upper()}"
      VALUE "FileVersion", "{version}"
      VALUE "LegalCopyright", "Copyright 2026 {author}"
      VALUE "ProductName", "OFF42"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
''')


if __name__ == "__main__":
    append_version_info(sys.argv[1], Path(sys.argv[2]))
