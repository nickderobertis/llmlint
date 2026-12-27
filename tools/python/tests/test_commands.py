"""The commands of this package, each run as its callers run it."""

import json
import os
import subprocess
import sys
import zipfile
from pathlib import Path

import pytest

TOOLS = Path(__file__).parent.parent
MANIFEST = """[project]
name = "made-up-sdk"
version = "0"
requires-python = ">=3.12"
dependencies = ["pydantic>=2"]

[build-system]
requires = ["hatchling==1.33.0"]
build-backend = "hatchling.build"

[tool.hatch.build.targets.wheel]
packages = ["made_up_sdk"]
"""
SDK = """
class DiscoveryPlugin:
    def __init__(self, name): self.name = name

class Note:
    def __init__(self, said): self.said = said
    def model_dump(self, **_): return self.said

async def note(ident, *, discovery=()):
    if ident == "none":
        error = ValueError("no such note"); error.exit_code = 2; raise error
    if ident == "broken": raise ValueError("it broke")
    return Note([ident, [each.name for each in discovery]])
"""


def test_the_driver_answers_a_line_for_each_question(tmp_path: Path) -> None:
    (tmp_path / "made_up_sdk.py").write_text(SDK, encoding="utf-8")
    asked = [
        {"function": "note", "operands": [ident], "options": options}
        for ident, options in [("a", {"discovery": [{"name": "x"}]}), ("none", {}), ("broken", {})]
    ]
    driven = subprocess.run(
        [sys.executable, "-m", "sdk_tools.driver", "made_up_sdk"],
        input="".join(f"{json.dumps(each)}\n" for each in asked),
        capture_output=True,
        check=True,
        text=True,
        env=os.environ | {"PYTHONPATH": str(tmp_path)},
    )
    assert [json.loads(line) for line in driven.stdout.splitlines()] == [
        {"document": ["a", ["x"]]},
        {"refused": "no such note", "exit_code": 2},
        {"failed": "ValueError('it broke')"},
    ]


def wheel(tmp_path: Path, manifest: str, version: str) -> subprocess.CompletedProcess[str]:
    package = tmp_path / "sdk"
    (package / "made_up_sdk").mkdir(parents=True)
    (package / "made_up_sdk" / "__init__.py").touch()
    (package / "pyproject.toml").write_text(manifest, encoding="utf-8")
    cargo = tmp_path / "Cargo.toml"
    cargo.write_text(f'[package]\nname = "made-up"\nversion = "{version}"\n', encoding="utf-8")
    command = [sys.executable, "-m", "sdk_tools.wheel", package, "--cargo", cargo]
    command += ["--program", "made-up-cli", "--out", tmp_path / "dist"]
    return subprocess.run(command, capture_output=True, check=False, text=True)


def test_a_wheel_has_its_programs_version_and_needs_it(tmp_path: Path) -> None:
    (tmp_path / "dist").mkdir()
    (tmp_path / "dist/made_up_sdk-1.2.2-py3-none-any.whl").touch()
    built = wheel(tmp_path, MANIFEST, "1.2.3")
    assert built.returncode == 0, built.stderr
    [path] = (tmp_path / "dist").glob("*.whl")
    assert path.name == "made_up_sdk-1.2.3-py3-none-any.whl"
    with zipfile.ZipFile(path) as archive:
        metadata = archive.read("made_up_sdk-1.2.3.dist-info/METADATA").decode()
    assert "Requires-Dist: made-up-cli==1.2.3" in metadata
    assert "Requires-Dist: pydantic>=2" in metadata


@pytest.mark.parametrize(
    ("manifest", "version", "why"),
    [
        (MANIFEST, "1.2.3-rc.1", "which is no release"),
        (MANIFEST.replace('"0"', '"1.0"'), "1.2.3", "0 times, not once"),
        (MANIFEST.replace("hatchling.build", "absent.build"), "1.2.3", "returned non-zero"),
    ],
)
def test_a_wheel_that_cannot_be_stamped_or_built_is_refused(
    tmp_path: Path, manifest: str, version: str, why: str
) -> None:
    refused = wheel(tmp_path, manifest, version)
    assert refused.returncode == 1
    assert why in refused.stderr
    assert "sdk-wheel: " in refused.stderr


@pytest.mark.parametrize("arguments", [[], ["ensure", "now"], ["run"], ["sync"]])
def test_uv_is_asked_one_way_or_not_at_all(arguments: list[str]) -> None:
    refused = subprocess.run(
        ["bun", TOOLS / "uv.mjs", *arguments], capture_output=True, check=False, text=True
    )
    assert refused.returncode == 2
    assert "usage: uv.mjs ensure" in refused.stderr
