#!/usr/bin/env python3
"""Package a compiled Moltke desktop binary with its docs and example content."""

from __future__ import annotations

import argparse
import re
import shutil
import tarfile
import tempfile
import zipfile
from pathlib import Path


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--platform", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--archive", required=True, choices=("zip", "tar.gz"))
    parser.add_argument("--output-dir", required=True, type=Path)
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    root = Path(__file__).resolve().parents[1]
    binary = args.binary.resolve()
    if not binary.is_file():
        raise SystemExit(f"release executable does not exist: {binary}")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", args.version):
        raise SystemExit("version must contain only letters, digits, dots, underscores, and hyphens")

    required_paths = ("README.md", "LICENSE", "THIRD_PARTY_LICENSES.md", "docs", "examples")
    for relative_path in required_paths:
        if not (root / relative_path).exists():
            raise SystemExit(f"required release content is missing: {relative_path}")
    if not any((root / "examples" / "mods").rglob("manifest.toml")):
        raise SystemExit("no example mod manifests were found under examples/mods")

    workspace_manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
    version_match = re.search(
        r"(?ms)^\[workspace\.package\]\s*.*?^version\s*=\s*\"([^\"]+)\"",
        workspace_manifest,
    )
    if version_match is None:
        raise SystemExit("could not read workspace package version from Cargo.toml")

    package_name = f"moltke-{args.version}-{args.platform}"
    args.output_dir.mkdir(parents=True, exist_ok=True)
    suffix = ".zip" if args.archive == "zip" else ".tar.gz"
    archive_path = args.output_dir / f"{package_name}{suffix}"
    executable_name = "moltke-app.exe" if args.platform.startswith("windows-") else "moltke-app"

    with tempfile.TemporaryDirectory(prefix="moltke-release-") as temporary:
        package_root = Path(temporary) / package_name
        package_root.mkdir()
        shutil.copy2(binary, package_root / executable_name)
        if not args.platform.startswith("windows-"):
            (package_root / executable_name).chmod(0o755)
        for relative_path in required_paths:
            source = root / relative_path
            destination = package_root / relative_path
            if source.is_dir():
                shutil.copytree(source, destination)
            else:
                shutil.copy2(source, destination)

        (package_root / "BUILD_INFO.txt").write_text(
            "\n".join(
                [
                    f"Release: {args.version}",
                    f"Platform: {args.platform}",
                    f"Workspace version: {version_match.group(1)}",
                    f"Executable: {executable_name}",
                    "Example mods and game data are under examples/.",
                    "",
                ]
            ),
            encoding="utf-8",
        )

        if args.archive == "zip":
            with zipfile.ZipFile(
                archive_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9
            ) as archive:
                for path in sorted(package_root.rglob("*")):
                    if path.is_file():
                        archive.write(path, path.relative_to(package_root.parent))
        else:
            with tarfile.open(archive_path, "w:gz") as archive:
                archive.add(package_root, arcname=package_name)

    print(f"Created {archive_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
