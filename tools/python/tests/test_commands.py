"""The commands of this package, each run as its callers run it."""

import json
import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

import pytest

TOOLS = Path(__file__).parent.parent
ROOT = TOOLS.parent.parent
# What building one gives is tests/sdks-packaging's, whose builds need a build backend.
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
        for ident, options in [
            ("a", {"discovery": [{"name": "x"}]}),
            ("none", {}),
            ("broken", {}),
            ("a", {"discovery": [{"name": "x"}, 42]}),
        ]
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
        {"failed": "TypeError('42 is no plugin entry')"},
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


@pytest.mark.parametrize(
    ("manifest", "version", "why"),
    [
        (MANIFEST, "1.2.3-rc.1", "which is no release"),
        (MANIFEST.replace('"0"', '"1.0"'), "1.2.3", "0 times, not once"),
    ],
)
def test_a_wheel_that_cannot_be_stamped_is_refused_before_anything_is_built(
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


# Stands in for uv, the machine's Python and the one of the environment it makes: each notes how it
# was called, and `pip install` leaves the uv that was asked for, or fails while a file says so.
STAND_IN = """#!{python}
import pathlib, shutil, sys
here, root = pathlib.Path(__file__), pathlib.Path({root!r})
name, arguments = here.name, sys.argv[1:]
with open(root / "calls", "a") as calls:
    print(name, *arguments, file=calls)
version = here.with_name("version")
match [name, *arguments]:
    case ["uv", "--version"]:
        print("uv", version.read_text())
    case ["uv", *asked]:
        sys.exit(7 if "fail" in asked else 0)
    case [_, "-m", "venv", folder]:
        (made := pathlib.Path(folder) / "bin").mkdir(parents=True)
        shutil.copy2(here, made / "python")
    case [_, "-m", "pip", *_, requirement]:
        if (root / "offline").exists():
            sys.exit("no network")
        shutil.copy2(here, here.with_name("uv"))
        version.write_text(requirement.removeprefix("uv=="))
"""


@pytest.mark.skipif(sys.platform == "win32", reason="the stand-ins are scripts with a `#!` line")
class TestUv:
    """The pinned uv: found, installed and run, in a checkout and on a machine made up here."""

    @pytest.fixture(autouse=True)
    def machine(self, tmp_path: Path) -> None:
        self.root = tmp_path / "checkout"
        self.bin = tmp_path / "bin"
        (self.root / "tools/python").mkdir(parents=True)
        self.bin.mkdir()
        shutil.copy2(TOOLS / "uv.mjs", self.root / "tools/python")
        (self.root / ".tool-versions").write_text("just 1.0.0\nuv 1.2.3\n", encoding="utf-8")
        self.program("python3")
        bun = shutil.which("bun")
        assert bun is not None
        self.path = os.pathsep.join([str(self.bin), str(Path(bun).parent)])
        self.bun = bun

    def program(self, name: str) -> None:
        path = self.bin / name
        path.write_text(STAND_IN.format(python=sys.executable, root=str(self.root)), "utf-8")
        path.chmod(0o755)

    def uv(self, *arguments: str) -> tuple[int, str, list[str]]:
        """The exit code, what was said, and every call but those that ask for a version."""
        calls = self.root / "calls"
        calls.unlink(missing_ok=True)
        ran = subprocess.run(
            [self.bun, self.root / "tools/python/uv.mjs", *arguments],
            capture_output=True,
            check=False,
            text=True,
            env={"PATH": self.path, "HOME": str(self.root)},
        )
        made = calls.read_text(encoding="utf-8").splitlines() if calls.exists() else []
        return ran.returncode, ran.stderr, [call for call in made if "--version" not in call]

    def sync(self) -> str:
        """The one sync there may be: of every member of the workspace, and never of its root."""
        workspace = tomllib.loads((ROOT / "pyproject.toml").read_text("utf-8"))["tool"]["uv"]
        manifests = [ROOT / at / "pyproject.toml" for at in workspace["workspace"]["members"]]
        names = [tomllib.loads(each.read_text("utf-8"))["project"]["name"] for each in manifests]
        members = " ".join(f"--package {name}" for name in names)
        return f"uv sync --quiet --frozen --project {self.root} {members}"

    def test_one_on_path_at_the_pin_is_used_and_only_the_members_are_synced(self) -> None:
        self.program("uv")
        (self.bin / "version").write_text("1.2.3", encoding="utf-8")
        assert self.uv("ensure") == (0, "", [self.sync()])
        in_place = f"uv run --no-sync --project {self.root} pytest -q"
        assert self.uv("run", "pytest", "-q") == (0, "", [in_place])
        assert self.uv("uv", "lock") == (0, "", ["uv lock"])
        assert self.uv("run", "fail")[0] == 7

    def test_another_version_is_passed_over_for_one_of_the_checkouts_own(self) -> None:
        self.program("uv")
        (self.bin / "version").write_text("1.2.4", encoding="utf-8")
        code, said, calls = self.uv("run", "pytest")
        assert (code, calls) == (1, [])
        assert "uv 1.2.3 (pinned in .tool-versions) is not installed; run just bootstrap" in said
        venv = self.root / ".dev/uv-1.2.3"
        install = "python -m pip install --quiet --disable-pip-version-check uv==1.2.3"
        assert self.uv("ensure") == (0, "", [f"python3 -m venv {venv}", install, self.sync()])
        assert self.uv("ensure") == (0, "", [self.sync()])

    def test_an_install_that_failed_says_what_to_do_and_is_done_over(self) -> None:
        (self.root / "offline").touch()
        code, said, _ = self.uv("ensure")
        assert code == 1
        assert "could not install uv 1.2.3" in said
        assert "can reach pypi.org, then run just bootstrap" in said
        (self.root / "offline").unlink()
        assert self.uv("ensure")[0] == 0

    def test_a_machine_without_python_or_a_checkout_without_a_pin_is_told(self) -> None:
        (self.bin / "python3").unlink()
        self.path = os.pathsep.join([str(self.bin)])
        assert "no python3 to install uv 1.2.3 with" in self.uv("ensure")[1]
        (self.root / ".tool-versions").write_text("just 1.0.0\n", encoding="utf-8")
        code, said, _ = self.uv("ensure")
        assert (code, "pins no `uv X.Y.Z`" in said) == (1, True)
