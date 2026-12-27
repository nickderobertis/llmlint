"""Build an SDK's wheel at its program's version, needing the program of that version.

`python -m sdk_tools.wheel <package> --cargo <Cargo.toml> --program <distribution> --out <folder>`
stages a copy of the package, whose own manifest names no version, and builds that with uv.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

RELEASE = re.compile(r"\d+\.\d+\.\d+")


def stamped(manifest: str, version: str, program: str) -> str:
    """`manifest` at `version`, needing `program` of that version."""
    for held, given in (
        (r'(?m)^version = "0"$', f'version = "{version}"'),
        (r"(?m)^dependencies = \[", f'dependencies = ["{program}=={version}", '),
    ):
        manifest, times = re.subn(held, given, manifest)
        if times != 1:
            raise ValueError(f"the manifest matches {held} {times} times, not once")
    return manifest


def build(package: Path, cargo: Path, program: str, out: Path) -> None:
    """Build the wheel of `package` into `out`."""
    version = tomllib.loads(cargo.read_text(encoding="utf-8"))["package"]["version"]
    if not isinstance(version, str) or not RELEASE.fullmatch(version):
        raise ValueError(f"{cargo} is at {version!r}, which is no release")
    for older in out.glob("*.whl"):
        # Whoever publishes the folder publishes everything in it.
        older.unlink()
    with tempfile.TemporaryDirectory() as scratch:
        stage = Path(scratch) / package.name
        shutil.copytree(package, stage, ignore=shutil.ignore_patterns("__pycache__", ".*"))
        manifest = stage / "pyproject.toml"
        text = stamped(manifest.read_text(encoding="utf-8"), version, program)
        manifest.write_text(text, encoding="utf-8")
        # `uv run` names itself there, for what it runs to use the same one.
        uv = [
            os.environ.get("UV", "uv"),
            "build",
            "--quiet",
            "--wheel",
            "--no-sources",
            "--out-dir",
            out.resolve(),
        ]
        subprocess.run([*uv, stage], check=True)


def main() -> None:
    """Build the wheel the arguments name."""
    parser = argparse.ArgumentParser(prog="sdk-wheel", description="Build an SDK's wheel.")
    parser.add_argument("package", type=Path)
    parser.add_argument("--cargo", type=Path, required=True)
    parser.add_argument("--program", required=True)
    parser.add_argument("--out", type=Path, required=True)
    given = parser.parse_args()
    try:
        build(given.package, given.cargo, given.program, given.out)
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f"sdk-wheel: {error}; mend that, then build again")


if __name__ == "__main__":
    main()
