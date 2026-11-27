#!/usr/bin/env python3
"""Provision a pinned PDFium Windows x64 runtime and its bundled licenses.

PDFIUM_ARCHIVE can point to the pinned archive instead of downloading it.
PDFIUM_DLL + PDFIUM_DLL_SHA256 + PDFIUM_LICENSE_DIR select a verified custom DLL.
"""
import hashlib
import http.client
import os
from pathlib import Path
import shutil
import struct
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.request

VERSION = "chromium/8125"
URL = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8125/pdfium-win-x64.tgz"
ARCHIVE_SHA256 = "9a964261760cff52570aabf038ab346d3a5034dd8b30d0d5fe8861235d356b8b"
DLL_SHA256 = "4b0dec92555d69437bef0df37be630181ab3e83a6823ca264ede355a4f2ef994"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def download_archive(url=URL):
    for attempt in range(3):
        try:
            with urllib.request.urlopen(url, timeout=60) as response:
                return response.read(100_000_001)
        except (urllib.error.URLError, TimeoutError, http.client.IncompleteRead) as error:
            if isinstance(error, urllib.error.HTTPError) and error.code not in (408, 429, 500, 502, 503, 504):
                raise
            if attempt == 2:
                raise
            delay = 2 ** (attempt + 1)
            print(f"PDFium download attempt {attempt + 1} failed ({error}); retry in {delay}s", file=sys.stderr)
            time.sleep(delay)


def check_dll(data):
    if len(data) < 64 or data[:2] != b"MZ":
        raise ValueError("PDFium DLL is not a PE executable")
    offset = struct.unpack_from("<I", data, 60)[0]
    if offset + 6 > len(data) or data[offset:offset + 4] != b"PE\0\0" or struct.unpack_from("<H", data, offset + 4)[0] != 0x8664:
        raise ValueError("PDFium DLL must be Windows x64")


def linux(output, arch):
    url = URL.replace("pdfium-win-x64", "pdfium-linux-" + arch)
    expected = {"x64": "e1c3ce6e270cb5e0c20816b379ad9f2c1309972697c505f508de92bf5e7d6659",
                "arm64": "8b8818f2ec57d1b213d952ca6d7f0ffeca9d0110487d0e20ad83ba918bc92efa"}[arch]
    override = os.environ.get("PDFIUM_ARCHIVE")
    archive = Path(override).read_bytes() if override else download_archive(url)
    if sha(archive) != expected:
        raise ValueError("Linux PDFium archive checksum mismatch")
    licenses = output / "licenses" / "pdfium"
    licenses.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryFile() as stream:
        stream.write(archive)
        stream.seek(0)
        with tarfile.open(fileobj=stream, mode="r:gz") as tar:
            for member in tar:
                if not member.isfile():
                    continue
                if member.name == "lib/libpdfium.so":
                    target = output / "libpdfium.so"
                elif member.name == "LICENSE" or member.name.startswith("licenses/"):
                    target = licenses / ("PDFium-LICENSE" if member.name == "LICENSE" else Path(member.name).name)
                else:
                    continue
                target.write_bytes(tar.extractfile(member).read())


def main():
    if len(sys.argv) == 3 and sys.argv[1] in ("--linux", "--linux-arm64"):
        return linux(Path(sys.argv[2]), "arm64" if sys.argv[1] == "--linux-arm64" else "x64")
    if len(sys.argv) != 2:
        raise ValueError("Usage: fetch-pdfium.py OUTPUT_DIRECTORY")
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    licenses = output / "licenses" / "pdfium"
    licenses.mkdir(parents=True, exist_ok=True)
    custom = os.environ.get("PDFIUM_DLL")
    if custom:
        expected = os.environ.get("PDFIUM_DLL_SHA256", "").lower()
        license_path = os.environ.get("PDFIUM_LICENSE_DIR")
        license_dir = Path(license_path) if license_path else None
        if not license_dir or len(expected) != 64 or not all(c in "0123456789abcdef" for c in expected) or not license_dir.is_dir():
            raise ValueError("Custom PDFIUM_DLL requires PDFIUM_DLL_SHA256 and PDFIUM_LICENSE_DIR")
        data = Path(custom).read_bytes()
        if sha(data) != expected:
            raise ValueError("Custom PDFium DLL SHA-256 mismatch")
        files = [p for p in license_dir.iterdir() if p.is_file()]
        if not files:
            raise ValueError("PDFIUM_LICENSE_DIR must contain license files")
        for p in files:
            shutil.copyfile(p, licenses / p.name)
    else:
        archive_path = os.environ.get("PDFIUM_ARCHIVE")
        if archive_path:
            archive = Path(archive_path).read_bytes()
        else:
            archive = download_archive()
        if sha(archive) != ARCHIVE_SHA256:
            raise ValueError("Pinned PDFium archive SHA-256 mismatch")
        with tempfile.TemporaryFile() as f:
            f.write(archive)
            f.seek(0)
            with tarfile.open(fileobj=f, mode="r:gz") as tar:
                members = {m.name: m for m in tar if m.isfile()}
                required = ["bin/pdfium.dll", "LICENSE"]
                if any(name not in members for name in required):
                    raise ValueError("Pinned PDFium archive is missing required files")
                data = tar.extractfile(members["bin/pdfium.dll"]).read()
                if sha(data) != DLL_SHA256:
                    raise ValueError("Pinned PDFium DLL SHA-256 mismatch")
                names = [name for name in members if name == "LICENSE" or name.startswith("licenses/")]
                if len(names) < 2:
                    raise ValueError("Pinned PDFium archive has no third-party notices")
                for name in names:
                    target = licenses / ("PDFium-LICENSE" if name == "LICENSE" else Path(name).name)
                    target.write_bytes(tar.extractfile(members[name]).read())
    check_dll(data)
    (output / "pdfium.dll").write_bytes(data)
    print(f"PDFium x64: {sha(data)} ({'custom' if custom else VERSION})")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, tarfile.TarError, http.client.IncompleteRead) as e:
        sys.exit(str(e))
