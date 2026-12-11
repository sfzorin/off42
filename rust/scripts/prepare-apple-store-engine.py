"""Prepare an isolated Cargo workspace for the iOS editors or the Mac App Store label editor."""

import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile


def locked_checksum(lock, name, version):
    for package in lock.split("[[package]]")[1:]:
        if f'name = "{name}"\nversion = "{version}"' in package:
            match = re.search(r'^checksum = "([0-9a-f]{64})"$', package, re.MULTILINE)
            if match:
                return match.group(1)
    raise ValueError(f"Could not verify {name} {version} in Cargo.lock")


def stage_crate(source, workspace, name, version, patch_name, lock, target):
    package = f"{name}-{version}"
    checksum = locked_checksum(lock, name, version)
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
    archives = list(cache.glob(f"*/{package}.crate"))
    if not archives:
        subprocess.run(["cargo", "fetch", "--locked", "--target", target], cwd=source, check=True)
        archives = list(cache.glob(f"*/{package}.crate"))
    archive = next((p for p in archives if hashlib.sha256(p.read_bytes()).hexdigest() == checksum), None)
    if archive is None:
        raise ValueError(f"No cached {package}.crate matches the locked checksum")

    vendor = workspace / "apple-store-deps"
    with tarfile.open(archive) as crate:
        for member in crate:
            path = Path(member.name)
            if path.parts[:1] != (package,) or ".." in path.parts or not (member.isfile() or member.isdir()):
                raise ValueError(f"Unexpected archive entry {member.name}")
            crate.extract(member, vendor)
    subprocess.run(["patch", "-f", "-p1", "-i", str(source / "scripts/apple-store-deps" / patch_name)],
                   cwd=vendor / package, check=True)
    return f"apple-store-deps/{package}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("product", choices=["ios", "mac-label"])
    parser.add_argument("workspace", type=Path, help="New workspace path for this build")
    args = parser.parse_args()
    source = Path(__file__).resolve().parents[1]
    workspace = args.workspace.resolve()
    workspace.mkdir(parents=True, exist_ok=False)
    for directory in ("apps", "crates", "native", "resources"):
        shutil.copytree(source / directory, workspace / directory)
    for filename in ("Cargo.toml", "Cargo.lock"):
        shutil.copyfile(source / filename, workspace / filename)
    target = "aarch64-apple-ios" if args.product == "ios" else "aarch64-apple-darwin"
    lock = (workspace / "Cargo.lock").read_text()
    crate_name = "off42-mobile" if args.product == "ios" else "label42"
    crate_manifest = workspace / "crates" / crate_name / "Cargo.toml"
    if args.product == "ios":
        # The store build compiles no tests; off42-mobile's test-only `zip` would clash with the pinned zip alias.
        manifest = crate_manifest.read_text()
        test_zip = 'zip = { version = "6", default-features = false, features = ["deflate"] }\n'
        if manifest.count(test_zip) == 1 and manifest.index(test_zip) > manifest.index("[dev-dependencies]"):
            crate_manifest.write_text(manifest.replace(test_zip, ""))
    if args.product == "mac-label":
        manifest = crate_manifest.read_text()
        old = 'xls42-core = { path = "../xls42-core" }'
        if manifest.count(old) != 1:
            raise ValueError("Review the label editor's spreadsheet dependency before building")
        crate_manifest.write_text(manifest.replace(old, 'xls42-core = { path = "../xls42-core", features = ["apple-store-system-hash"] }'))

    with (workspace / "Cargo.toml").open("a") as patches, crate_manifest.open("a") as dependencies:
        patches.write("\n[patch.crates-io]\n")
        dependencies.write('\n[target.\'cfg(target_vendor = "apple")\'.dependencies]\n')
        for version in ("6.0.0", "9.4.1"):
            alias = "zip-v" + version.split(".")[0]
            path = stage_crate(source, workspace, "zip", version,
                               f"zip-{version}-apple-cleartext-only.patch", lock, target)
            patches.write(f'{alias} = {{ package = "zip", path = "{path}" }}\n')
            dependencies.write(f'{alias} = {{ package = "zip", version = "={version}", '
                               'default-features = false, features = ["apple-cleartext-only"] }\n')
        if args.product == "ios":
            path = stage_crate(source, workspace, "lopdf", "0.47.0", "lopdf-ios-system-pdf.patch", lock, target)
            patches.write(f'lopdf = {{ path = "{path}" }}\n')
    # Only the source of the three pinned crates may change when resolving the store workspace.
    subprocess.run(["cargo", "metadata", "--format-version", "1", "--filter-platform", target],
                   cwd=workspace, stdout=subprocess.DEVNULL, check=True)
    def packages(contents):
        return {(re.search(r'^name = "(.+)"$', block, re.M).group(1),
                 re.search(r'^version = "(.+)"$', block, re.M).group(1))
                for block in contents.split("[[package]]")[1:]}
    if packages(lock) != packages((workspace / "Cargo.lock").read_text()):
        raise ValueError("Preparing the store workspace changed the locked package versions")


if __name__ == "__main__":
    main()
