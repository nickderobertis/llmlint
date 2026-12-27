"""Each function asked of a stand-in that answers with the documents every reader is held to."""

import asyncio
import json
import sys
from collections.abc import Awaitable, Callable
from pathlib import Path

import pytest
from pydantic import TypeAdapter, ValidationError

import llmlint_sdk
from llmlint_sdk import DiscoveryPlugin, LlmlintError, documents

EXAMPLES = Path(__file__).parents[3] / "tests/fixtures/history_documents"
SCRIPT = (
    Path(sys.executable)
    .with_name("sdk-stand-in")
    .with_suffix(".exe" if sys.platform == "win32" else "")
)

ASKED: list[tuple[Callable[..., Awaitable[documents.Document]], str, tuple, dict, list[str]]] = [
    (
        llmlint_sdk.rule_set,
        "rule-set",
        (),
        {"config": "a.yml"},
        ["rules", "--all", "--config=a.yml"],
    ),
    (
        llmlint_sdk.history_overview,
        "history-overview",
        (),
        {"discovered_by": "local"},
        ["history", "overview", "--discovered-by=local"],
    ),
    (
        llmlint_sdk.history_runs,
        "history-list",
        (),
        {"label": ["a=1", "b=2"], "sort": "failed", "limit": 5},
        ["history", "runs", "--label=a=1", "--label=b=2", "--sort=failed", "--limit=5"],
    ),
    (llmlint_sdk.history_run, "history-run", ("latest",), {}, ["history", "run"]),
    (llmlint_sdk.history_diff, "history-diff", ("latest",), {}, ["history", "diff"]),
    (
        llmlint_sdk.history_conversation,
        "history-conversation",
        ("latest", 1),
        {"dir": Path("kept")},
        ["history", "conversation", "--dir=kept"],
    ),
    (
        llmlint_sdk.history_rules,
        "history-rules",
        (),
        {"outcome": ["fail", "errored"]},
        ["history", "rules", "--outcome=fail", "--outcome=errored"],
    ),
    (
        llmlint_sdk.history_rule,
        "history-rule",
        ("errors_say",),
        {"since": "2026-06-01"},
        ["history", "rule", "--since=2026-06-01"],
    ),
    (
        llmlint_sdk.history_refresh,
        "history-refresh",
        (),
        {"discovery": [DiscoveryPlugin(name="other", command=["other"])]},
        [
            "history",
            "refresh",
            '--discovery={"name": "other", "command": ["other"], "env": []}',
        ],
    ),
    (
        llmlint_sdk.history_usage,
        "history-usage",
        (),
        {"discovery": []},
        ["history", "usage", "--no-discovery"],
    ),
    (
        llmlint_sdk.history_prune,
        "history-prune",
        (),
        {"keep": 3, "yes": True},
        ["history", "prune", "--keep=3", "--yes"],
    ),
]


@pytest.mark.parametrize(
    ("function", "name", "operands", "options", "command"), ASKED, ids=[each[1] for each in ASKED]
)
def test_a_function_asks_its_command_and_gives_its_document(
    function: Callable[..., Awaitable[documents.Document]],
    name: str,
    operands: tuple,
    options: dict,
    command: list[str],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    example = EXAMPLES / f"{name}.json"
    monkeypatch.setenv("LLMLINT_BIN", str(SCRIPT))
    monkeypatch.setenv("STAND_IN_ASKED", str(tmp_path / "asked"))
    monkeypatch.setenv("STAND_IN_ANSWER", str(example))

    async def ask() -> documents.Document:
        return await function(*operands, **options)

    document = asyncio.run(ask())
    given = json.loads(example.read_text(encoding="utf-8"))
    assert document.model_dump(mode="json", exclude_unset=True) == given
    asked = json.loads((tmp_path / "asked").read_text(encoding="utf-8"))
    behind = ["--", *map(str, operands)] if operands else []
    assert asked == [*command, "--format=json", *behind]

    monkeypatch.setenv("STAND_IN_REFUSAL", "llmlint: error: it says why")
    with pytest.raises(LlmlintError, match="^llmlint: error: it says why$") as refused:
        asyncio.run(ask())
    assert refused.value.exit_code == 1


def model(example: Path) -> TypeAdapter:
    words = example.name.split(".")[0].split("-")
    return TypeAdapter(getattr(documents, "".join(word.title() for word in words)))


@pytest.mark.parametrize("example", sorted(EXAMPLES.glob("*.json")), ids=lambda path: path.stem)
def test_every_example_document_is_read_as_it_was_written(example: Path) -> None:
    read = model(example).validate_json(example.read_text(encoding="utf-8"))
    written = read.model_dump(mode="json", exclude_unset=True)
    assert written == json.loads(example.read_text(encoding="utf-8"))


@pytest.mark.parametrize(
    ("name", "said", "instead"),
    [
        ("history-list", '"total"', '"count"'),
        ("history-prune", '"applied": false', '"applied": "no"'),
        ("history-refresh", '"state": "ok"', '"state": "fine"'),
    ],
)
def test_a_renamed_member_a_wrong_type_and_an_unknown_word_are_refused(
    name: str, said: str, instead: str
) -> None:
    text = (EXAMPLES / f"{name}.json").read_text(encoding="utf-8")
    assert said in text
    with pytest.raises(ValidationError):
        model(Path(name)).validate_json(text.replace(said, instead))
