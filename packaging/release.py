"""Validate stable release versions and collect exactly the expected native packages."""

import argparse
import hashlib
from pathlib import Path
import re
import shutil
import tomllib


def version_for(tag):
    with Path("Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["package"]["version"]
    if not re.fullmatch(r"(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}", version):
        raise ValueError(f"Expected a stable X.Y.Z version, got {version}")
    if tag is not None and tag != f"v{version}":
        raise ValueError(f"Tag {tag!r} does not match Cargo.toml: v{version}")
    return version


def collect(source, output, version):
    expected = {
        f"SNotice-{version}-macos-arm64.dmg",
        f"SNotice-{version}-macos-arm64.zip",
        f"SNotice-{version}-windows-x64-setup.exe",
        f"SNotice-{version}-windows-x64.zip",
        f"snotice_{version}_amd64.deb",
    }
    files = sorted(source.glob("*/*"))
    names = expected | {f"{name}.sha256" for name in expected}
    if sorted(path.name for path in files) != sorted(names):
        raise ValueError(f"Missing, duplicate or unexpected assets: {files}")
    checksums = []
    for path in files:
        if path.name not in expected:
            continue
        if not path.stat().st_size:
            raise ValueError(f"Empty asset: {path}")
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        line = f"{digest}  {path.name}"
        if path.with_name(path.name + ".sha256").read_text("ascii") != line + "\n":
            raise ValueError(f"Invalid SHA-256 file for {path.name}")
        checksums.append(line)
    output.mkdir()
    for path in files:
        shutil.copyfile(path, output / path.name)
    (output / "SHA256SUMS").write_text("\n".join(checksums) + "\n", encoding="ascii")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag")
    parser.add_argument("--collect", nargs=2, type=Path, metavar=("SOURCE", "OUTPUT"))
    args = parser.parse_args()
    version = version_for(args.tag)
    if args.collect:
        collect(*args.collect, version)
    print(version)
