"""A question asked of a real program, the stand-in (`sdk_tools.stand_in`)."""

import asyncio
import contextlib
import json
import os
import shutil
import sys
from collections.abc import Sequence
from pathlib import Path

import pytest
from pydantic import Field

from sdk_tools.program import (
    DiscoveryPlugin,
    Document,
    Program,
    ProgramError,
    Question,
    Settings,
)


class StandInError(ProgramError):
    pass


class Note(Document):
    text: str
    pass_: int = Field(alias="pass")


class NoteOptions(Settings, total=False):
    tag: Sequence[str] | str
    limit: int
    yes: bool


PROGRAM = Program(
    name="sdk-stand-in",
    variable="SDK_STAND_IN_BIN",
    distribution="made-up-notes",
    refusal=StandInError,
)
NOTE = Question(command=("notes", "one"), document=Note, options=NoteOptions)
SAID = '{"text": "It is said.", "pass": 1}'
SCRIPT = (
    Path(sys.executable)
    .with_name("sdk-stand-in")
    .with_suffix(".exe" if sys.platform == "win32" else "")
)


@pytest.fixture(autouse=True)
def asked(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    answer = tmp_path / "answer.json"
    answer.write_text(SAID, encoding="utf-8")
    monkeypatch.setenv("STAND_IN_ASKED", str(tmp_path / "asked.json"))
    monkeypatch.setenv("STAND_IN_ANSWER", str(answer))
    return tmp_path / "asked.json"


def ask(*operands: str | int, **options: object) -> Note:
    return asyncio.run(PROGRAM.ask(NOTE, {"program": SCRIPT} | options, *operands))


def refusal(**options: object) -> StandInError:
    with pytest.raises(StandInError) as refused:
        ask(**options)
    return refused.value


def test_each_option_is_one_argument_with_its_value(asked: Path) -> None:
    plugin = DiscoveryPlugin(name="other", command=["/srv/example/plugin", "it is"], env=["PATH"])
    ask(
        "-x",
        3,
        cwd=Path("example"),
        dir=None,
        discovery=[plugin],
        refresh=True,
        tag=["a", "--yes"],
        limit=0,
        yes=False,
    )
    entry = '{"name": "other", "command": ["/srv/example/plugin", "it is"], "env": ["PATH"]}'
    assert json.loads(asked.read_text(encoding="utf-8")) == [
        "notes",
        "one",
        "--cwd=example",
        f"--discovery={entry}",
        "--refresh",
        "--tag=a",
        "--tag=--yes",
        "--limit=0",
        "--format=json",
        "--",
        "-x",
        "3",
    ]
    ask(discovery=[], tag=[])
    given = json.loads(asked.read_text(encoding="utf-8"))
    assert given == ["notes", "one", "--no-discovery", "--format=json"]


def test_an_option_that_is_none_is_a_type_error() -> None:
    with pytest.raises(TypeError, match="no option is named tags"):
        ask(tags="a")
    with pytest.raises(TypeError, match="tag cannot be 1.5"):
        ask(tag=1.5)


def test_a_document_keeps_its_names(tmp_path: Path) -> None:
    (tmp_path / "answer.json").write_text(SAID[:-1] + ', "later": true}', encoding="utf-8")
    note = ask()
    assert (note.text, note.pass_) == ("It is said.", 1)
    assert json.loads(note.model_dump_json()) == json.loads(SAID)


def test_a_refusal_is_the_programs_own_words_and_code(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("STAND_IN_REFUSAL", "error: there is no such note")
    refused = refusal()
    assert (str(refused), refused.exit_code) == ("error: there is no such note", 1)
    monkeypatch.setenv("STAND_IN_REFUSAL", " ")
    assert str(refusal()) == "sdk-stand-in ended with exit code 1"


@pytest.mark.parametrize(
    ("said", "why"),
    [("no JSON", "Invalid JSON"), ('{"text": "a"}', "Field required"),
     ('{"text": 1, "pass": 1}', "valid string"), ('{"text": "a", "pass": "1"}', "valid integer")],
)  # fmt: skip
def test_an_answer_outside_its_schema_is_refused(tmp_path: Path, said: str, why: str) -> None:
    (tmp_path / "answer.json").write_text(said, encoding="utf-8")
    refused = refusal()
    assert refused.exit_code is None
    assert "sdk-stand-in printed no Note" in str(refused)
    assert why in str(refused)


def test_the_program_is_named_or_the_variables_or_installed_or_on_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    absent = refusal(program=tmp_path / "absent")
    assert absent.exit_code is None
    assert "install made-up-notes, or name the program with `program` or SDK_" in str(absent)
    assert "is a batch file" in str(refusal(program="stand-in.cmd"))

    monkeypatch.setenv("SDK_STAND_IN_BIN", str(tmp_path / "of-the-variable"))
    assert ask().text == "It is said."
    assert "of-the-variable" in str(refusal(program=None))
    monkeypatch.setenv("SDK_STAND_IN_BIN", "")

    # Installed as a wheel's own command is, and noted where a distribution notes its files.
    site, scripts = tmp_path / "site", tmp_path / "scripts"
    record = site / "made_up_notes-1.dist-info"
    record.mkdir(parents=True)
    scripts.mkdir()
    (record / "METADATA").write_text("Name: made-up-notes\nVersion: 1\n", encoding="utf-8")
    (record / "RECORD").write_text(f"../scripts/{SCRIPT.name},,\n", encoding="utf-8")
    monkeypatch.syspath_prepend(str(site))
    monkeypatch.setenv("PATH", str(tmp_path))
    assert "it is not on PATH" in str(refusal(program=None))
    shutil.copy2(SCRIPT, scripts)
    assert ask(program=None).text == "It is said."
    shutil.rmtree(scripts)
    monkeypatch.setenv("PATH", os.pathsep.join([str(tmp_path), str(SCRIPT.parent)]))
    assert ask(program=None).text == "It is said."


def test_a_question_nobody_waits_for_ends_its_program(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("STAND_IN_ANSWER")

    async def give_up() -> None:
        called: asyncio.Future[asyncio.StreamReader] = asyncio.get_running_loop().create_future()
        server = await asyncio.start_server(
            lambda reader, _writer: called.set_result(reader), "127.0.0.1"
        )
        port = server.sockets[0].getsockname()[1]
        monkeypatch.setenv("STAND_IN_CALLS", str(port))
        # The stand-in waits longer than this unless it is ended.
        async with asyncio.timeout(30):
            question = asyncio.create_task(PROGRAM.ask(NOTE, {"program": SCRIPT}))
            line = await called
            question.cancel()
            with pytest.raises(asyncio.CancelledError):
                await question
            # The line closes when the program is gone: at its end, or cut off on Windows.
            with contextlib.suppress(ConnectionError):
                assert await line.read() == b""
        server.close()

    asyncio.run(give_up())
