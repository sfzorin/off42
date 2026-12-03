#!/usr/bin/env python3
"""Cargo test runner for Linux. Put the pinned PDFium library next to each PDF test executable."""
import os
from pathlib import Path
import sys

binary = Path(sys.argv[1]).resolve()
if binary.name.startswith(("pdf42-", "suite42_pdf_raster-")):
    library = Path(__file__).resolve().parents[1] / "target/debug/deps/libpdfium.so"
    if not library.is_file():
        sys.exit("Provision PDFium with fetch-pdfium.py before running PDF tests")
    target = binary.with_name(library.name)
    if target != library and not target.exists():
        target.symlink_to(library)
os.execv(binary, [str(binary), *sys.argv[2:]])
