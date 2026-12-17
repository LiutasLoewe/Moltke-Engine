#!/usr/bin/env python3
"""Generate or verify the locked Cargo dependency license inventory."""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path
from urllib.parse import quote


def inventory(root: Path) -> str:
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    )
    metadata = json.loads(result.stdout)
    packages = [package for package in metadata["packages"] if package["source"]]
    packages.sort(key=lambda package: (package["name"].casefold(), package["version"]))

    missing = [
        f"{package['name']} {package['version']}"
        for package in packages
        if not package.get("license") and not package.get("license_file")
    ]
    if missing:
        raise ValueError("missing license metadata: " + ", ".join(missing))

    rows = [
        "# Third-party dependency license inventory",
        "",
        "This inventory covers the locked Cargo dependency graph. License expressions and package links come from each dependency's Cargo package metadata. Moltke itself is licensed under MPL-2.0; see [LICENSE](LICENSE).",
        "",
        f"Dependency packages: {len(packages)}.",
        "",
        "| Package | Version | Declared license | Source |",
        "| --- | --- | --- | --- |",
    ]
    for package in packages:
        name = package["name"]
        version = package["version"]
        license_expression = package.get("license")
        if not license_expression:
            license_file = Path(package["license_file"]).name
            license_expression = f"license file: {license_file}"
        if package["source"].startswith("registry+"):
            source_url = f"https://crates.io/crates/{quote(name)}/{quote(version)}"
        else:
            source_url = package.get("repository") or package.get("homepage")
        source = f"[package]({source_url})" if source_url else "package metadata"
        rows.append(
            "| "
            + " | ".join(
                value.replace("|", "\\|").replace("\n", " ")
                for value in (name, version, license_expression, source)
            )
            + " |"
        )
    return "\n".join(rows) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="fail if THIRD_PARTY_LICENSES.md differs from the locked dependency graph",
    )
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    output = root / "THIRD_PARTY_LICENSES.md"
    try:
        expected = inventory(root)
    except (OSError, subprocess.CalledProcessError, json.JSONDecodeError, ValueError) as error:
        print(f"could not build dependency license inventory: {error}", file=sys.stderr)
        return 1

    if args.check:
        if not output.is_file() or output.read_text(encoding="utf-8") != expected:
            print(
                "THIRD_PARTY_LICENSES.md is out of date; run "
                "python scripts/generate_third_party_licenses.py",
                file=sys.stderr,
            )
            return 1
        print(f"Verified {output.name}")
        return 0

    output.write_text(expected, encoding="utf-8", newline="\n")
    print(f"Wrote {output.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
