"""Each function asked of a stand-in that answers with the documents every reader is held to."""

import asyncio
import json
import sys
from collections.abc import Awaitable, Callable
from pathlib import Path

import pytest
from pydantic import TypeAdapter, ValidationError

# The module, since pytest takes a name beginning with `test_` for a test.
import llmlint_test_sdk as sdk
from llmlint_test_sdk import DiscoveryPlugin, LlmlintTestError, documents

EXAMPLES = Path(__file__).parents[3] / "tests/fixtures/history_documents"
SCRIPT = (
    Path(sys.executable)
    .with_name("sdk-stand-in")
    .with_suffix(".exe" if sys.platform == "win32" else "")
)

OTHER = '{"name": "other", "command": ["other"], "env": []}'
ASKED: list[tuple[str, Callable[[], Awaitable[documents.Document]], list[str]]] = [
    (
        "rule-examples",
        lambda: sdk.rule_examples(cases=["split", "add-*"], rule="small", cwd=Path("shop")),
        ["examples", "--rule=small", "--cwd=shop", "--format=json", "--", "split", "add-*"],
    ),
    ("rule-examples", lambda: sdk.rule_examples(config="a.yaml"), ["examples", "--config=a.yaml"]),
    (
        "test-suites",
        lambda: sdk.test_suites(status=["failed", "errored"], as_expected="no", limit=5),
        [
            *("history", "suites", "--status=failed", "--status=errored"),
            *("--as-expected=no", "--limit=5"),
        ],
    ),
    # The names of its own come last, over the same setting in `set`.
    (
        "test-suite",
        lambda: sdk.test_suite(
            "one",
            dir=Path("kept"),
            set="history.dir=other",
            discovery=[DiscoveryPlugin(name="other", command=["other"])],
        ),
        [
            *("history", "suite", "--set=history.dir=other", '--set=history.dir="kept"'),
            *(f"--set=history.discovery=[{OTHER}]", "--format=json", "--", "one"),
        ],
    ),
    (
        "test-cases",
        lambda: sdk.test_cases(rule=["small", "docs_hold"], search="split", sort="name"),
        [
            *("history", "cases", "--rule=small", "--rule=docs_hold"),
            *("--search=split", "--sort=name"),
        ],
    ),
    (
        "test-case",
        lambda: sdk.test_case("split", repository="github.com/acme/shop", discovered_by="local"),
        [
            *("history", "case", "--repository=github.com/acme/shop", "--discovered-by=local"),
            *("--format=json", "--", "split"),
        ],
    ),
    (
        "test-evaluations",
        lambda: sdk.test_evaluations(rule="small", since="2026-06-01"),
        ["history", "evaluations", "--rule=small", "--since=2026-06-01"],
    ),
    (
        "test-lint",
        lambda: sdk.test_run("one", "split"),
        ["history", "run", "--format=json", "--", "one", "split"],
    ),
    (
        "test-lint",
        lambda: sdk.test_run(session="judge-1", refresh=True),
        ["history", "run", "--session=judge-1", "--refresh"],
    ),
    (
        "test-lint.diff",
        lambda: sdk.test_diff("one", "split"),
        ["history", "diff", "--format=json", "--", "one", "split"],
    ),
    (
        "test-lint.conversation",
        lambda: sdk.test_conversation("one", "split", 1),
        ["history", "conversation", "--format=json", "--", "one", "split", "1"],
    ),
    (
        "test-refresh",
        lambda: sdk.test_refresh(discovery=[], discovered_by="local"),
        ["history", "refresh", "--discovered-by=local", "--set=history.discovery=[]"],
    ),
    ("test-usage", lambda: sdk.test_usage(dir=None), ["history", "usage"]),
    (
        "test-prune",
        lambda: sdk.test_prune(keep=3, yes=True, set=["max_parallel=2"]),
        ["history", "prune", "--keep=3", "--yes", "--set=max_parallel=2"],
    ),
]


@pytest.mark.parametrize(("name", "ask", "command"), ASKED, ids=[each[0] for each in ASKED])
def test_a_function_asks_its_command_and_gives_its_document(
    name: str,
    ask: Callable[[], Awaitable[documents.Document]],
    command: list[str],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    example = EXAMPLES / f"{name}.json"
    monkeypatch.setenv("LLMLINT_TEST_BIN", str(SCRIPT))
    monkeypatch.setenv("STAND_IN_ASKED", str(tmp_path / "asked"))
    monkeypatch.setenv("STAND_IN_ANSWER", str(example))

    async def answer() -> documents.Document:
        return await ask()

    document = asyncio.run(answer())
    given = json.loads(example.read_text(encoding="utf-8"))
    assert document.model_dump(mode="json", exclude_unset=True) == given
    asked = json.loads((tmp_path / "asked").read_text(encoding="utf-8"))
    assert asked == (command if "--" in command else [*command, "--format=json"])

    monkeypatch.setenv("STAND_IN_REFUSAL", "llmlint-test: it says why")
    with pytest.raises(LlmlintTestError, match="^llmlint-test: it says why$") as refused:
        asyncio.run(answer())
    assert refused.value.exit_code == 1


def test_an_option_no_question_has_is_refused_by_name() -> None:
    # A history of every repository is asked from no directory, which a caller with options out
    # of a file can miss.
    given = json.loads('{"cwd": "shop"}')
    with pytest.raises(TypeError, match="^no option is named cwd$"):
        asyncio.run(sdk.test_usage(**given))


def model(name: str) -> TypeAdapter:
    words = name.split(".")[0].split("-")
    return TypeAdapter(getattr(documents, "".join(word.title() for word in words)))


@pytest.mark.parametrize("example", sorted(EXAMPLES.glob("*.json")), ids=lambda path: path.stem)
def test_every_example_document_is_read_as_it_was_written(example: Path) -> None:
    text = example.read_text(encoding="utf-8")
    read = model(example.stem).validate_json(text)
    assert read.model_dump(mode="json", exclude_unset=True) == json.loads(text)


@pytest.mark.parametrize(
    ("name", "said", "instead"),
    [
        ("test-suites", '"case_count"', '"cases"'),
        ("test-prune", '"applied": false', '"applied": "no"'),
        ("rule-examples", '"verdict": "fail"', '"verdict": "bad"'),
        # In llmlint's own document, inside.
        ("test-lint", '"outcome": "pass"', '"outcome": "fine"'),
    ],
)
def test_a_renamed_member_a_wrong_type_and_an_unknown_word_are_refused(
    name: str, said: str, instead: str
) -> None:
    text = (EXAMPLES / f"{name}.json").read_text(encoding="utf-8")
    assert said in text
    with pytest.raises(ValidationError):
        model(name).validate_json(text.replace(said, instead))
