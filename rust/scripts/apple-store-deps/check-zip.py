#!/usr/bin/env python3
"""Exercise the normal and Apple Store modes of both already-patched, pinned crates."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("zip6", type=Path)
parser.add_argument("zip9", type=Path)
parser.add_argument("--target-dir", type=Path, help="optional scratch Cargo target directory")
args = parser.parse_args()
dependencies = []
for name, source, version in [("zip6", args.zip6, "6.0.0"), ("zip9", args.zip9, "9.4.1")]:
    path = json.dumps(str(source.resolve()))
    dependencies.append(
        f'{name} = {{ package="zip", version="={version}", path={path}, '
        'default-features=false, features=["deflate"] }'
    )

with tempfile.TemporaryDirectory(prefix="off42-zip-check-") as temporary:
    root = Path(temporary)
    (root / "src").mkdir()
    shutil.copyfile(Path(__file__).with_name("zip-regression.rs"), root / "src" / "main.rs")
    (root / "Cargo.toml").write_text(
        """[package]
name = "off42-apple-zip-check"
version = "0.1.0"
edition = "2021"

[features]
apple-store = ["zip6/apple-cleartext-only", "zip9/apple-cleartext-only"]

[dependencies]
""" + "\n".join(dependencies) + "\n"
    )
    (root / "plain.txt").write_text("plain fixture")
    (root / "secret.txt").write_text("encrypted fixture")
    mixed = root / "mixed.zip"
    for options, filename in [([], "plain.txt"), (["-P", "qa-known-password"], "secret.txt")]:
        subprocess.run(["zip", "-q", *options, str(mixed), filename], cwd=root, check=True)
    target = args.target_dir.resolve() if args.target_dir else root / "target"
    for features in [[], ["--features", "apple-store"]]:
        subprocess.run(
            ["cargo", "run", "--offline", "--target-dir", str(target), *features, "--", str(mixed)],
            cwd=root, check=True,
        )
