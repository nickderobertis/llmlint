# Generated from tools/python/sdk_tools/program.py. Do not edit.
"""How an SDK finds its program, asks it a question, and holds the answer to its schema."""

from __future__ import annotations

import asyncio
import json
import os
import shutil
import sys
from collections.abc import Mapping, Sequence
from dataclasses import asdict, dataclass
from importlib import metadata
from pathlib import Path
from typing import TypedDict

from pydantic import BaseModel, ConfigDict, ValidationError


class Document(BaseModel):
    """A part of a document. A member it does not know is a later program's, and let be.

    One whose name is a word of Python's own ends in an underscore, and is dumped without it.
    """

    model_config = ConfigDict(extra="ignore", frozen=True, serialize_by_alias=True, strict=True)


def no_boolean(value: object) -> object:
    """Refuse the `True` that Python holds equal to 1 where a document has a number."""
    if isinstance(value, bool):
        raise ValueError("a boolean is no number")
    return value


@dataclass(frozen=True, kw_only=True)
class DiscoveryPlugin:
    """A program that adds runs and rules recorded somewhere else to this machine's own."""

    name: str
    """What its runs are listed as discovered by."""
    command: Sequence[str]
    """The program and its arguments, run with no shell."""
    env: Sequence[str] = ()
    """The names of the environment variables it may see."""


class Location(TypedDict, total=False):
    """Where a question is asked, and of which program."""

    program: str | os.PathLike[str] | None
    """The program to run, by path or by its name on `PATH`."""
    cwd: str | os.PathLike[str] | None
    """The directory its configuration is looked for from."""
    dir: str | os.PathLike[str] | None
    """The history directory, above the environment and every config."""


class Settings(Location, total=False):
    """What every question about history takes."""

    discovery: Sequence[DiscoveryPlugin] | None
    """The discovery plugins to answer over, above the environment and the config; empty for
    `local` alone."""
    refresh: bool
    """Ask the discovery plugins for what is new first."""


class ProgramError(Exception):
    """Why a program gave no answer."""

    def __init__(self, message: str, exit_code: int | None) -> None:
        """Keep the message and the code the program refused with.

        The code is `None` where the program did not run to a refusal.
        """
        super().__init__(message)
        self.exit_code = exit_code


@dataclass(frozen=True, kw_only=True)
class Question[Answer: Document]:
    """A command that prints one document, and the options it takes."""

    command: Sequence[str]
    document: type[Answer]
    options: type[Location]


@dataclass(frozen=True, kw_only=True)
class Program:
    """The program an SDK asks, and how it is found."""

    name: str
    variable: str
    """The environment variable naming the program to run."""
    distribution: str
    """The distribution that installs it beside the SDK."""
    refusal: type[ProgramError]

    async def ask[Answer: Document](
        self, question: Question[Answer], options: Mapping[str, object], *operands: str | int
    ) -> Answer:
        """Ask `question`, and give its document held to its schema."""
        arguments = [*question.command, *_flags(question.options, options), "--format=json"]
        if operands:
            arguments += ["--", *map(str, operands)]
        code, stdout, stderr = await self._run(options.get("program"), arguments)
        if code != 0:
            said = stderr.decode(errors="replace").strip()
            raise self.refusal(said or f"{self.name} ended with exit code {code}", code)
        try:
            return question.document.model_validate_json(stdout)
        except ValidationError as error:
            name = question.document.__name__
            raise self.refusal(f"{self.name} printed no {name}: {error}", None) from error

    async def _run(self, explicit: object, arguments: Sequence[str]) -> tuple[int, bytes, bytes]:
        path = ""
        try:
            path = self._found(explicit)
            process = await asyncio.create_subprocess_exec(
                path,
                *arguments,
                stdin=asyncio.subprocess.DEVNULL,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE,
            )
        except OSError as error:
            # Windows does not say which program it could not start.
            at = f" at {path}" if path else ""
            raise self.refusal(
                f"could not run {self.name}{at}: {error}; install {self.distribution}, or name the "
                f"program with `program` or {self.variable}",
                None,
            ) from error
        try:
            stdout, stderr = await process.communicate()
        except asyncio.CancelledError:
            # Nobody waits for the answer any more. Asked to end, it ends what it started too.
            process.terminate()
            await process.wait()
            raise
        return process.returncode or 0, stdout, stderr

    def _found(self, explicit: object) -> str:
        named = str(explicit) if explicit is not None else os.environ.get(self.variable)
        path = named or self._installed() or _on_path(self.name)
        if path is None:
            raise FileNotFoundError("it is not on PATH")
        if Path(path).suffix.lower() in {".bat", ".cmd"}:
            raise PermissionError(f"{path} is a batch file, which would read an answer's text")
        return path

    def _installed(self) -> str | None:
        try:
            installed = metadata.distribution(self.distribution)
        except metadata.PackageNotFoundError:
            return None
        for file in installed.files or []:
            if file.name in {self.name, f"{self.name}.exe"}:
                path = Path(str(installed.locate_file(file))).resolve()
                if path.is_file() and os.access(path, os.X_OK):
                    return str(path)
        return None


def _on_path(name: str) -> str | None:
    return shutil.which(f"{name}.exe" if sys.platform == "win32" else name)


def _flags(known: type[Location], options: Mapping[str, object]) -> list[str]:
    """`options` as flags.

    A name and its value are one argument, so a value beginning with a dash is never read as
    another flag.
    """
    flags: list[str] = []
    for name, value in options.items():
        if name not in known.__annotations__:
            raise TypeError(f"no option is named {name}")
        flag = f"--{name.replace('_', '-')}"
        match value:
            case _ if name == "program":
                pass
            case None | False:
                pass
            case True:
                flags.append(flag)
            case str() | int() | os.PathLike():
                flags.append(f"{flag}={os.fspath(value) if not isinstance(value, int) else value}")
            case Sequence() if name == "discovery" and not value:
                flags.append("--no-discovery")
            case Sequence():
                flags += [f"{flag}={_text(each)}" for each in value]
            case _:
                raise TypeError(f"{name} cannot be {value!r}")
    return flags


def _text(value: object) -> str:
    return json.dumps(asdict(value)) if isinstance(value, DiscoveryPlugin) else str(value)
