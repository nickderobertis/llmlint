"""One function for each question llmlint-test answers about suite runs, cases and examples."""

from __future__ import annotations

import json
import os
from collections.abc import Iterator, Mapping, Sequence
from dataclasses import asdict
from typing import Unpack, cast

from ._generated.documents import (
    RuleExamples,
    TestCase,
    TestCases,
    TestEvaluations,
    TestLint,
    TestPrune,
    TestRefresh,
    TestSuite,
    TestSuites,
    TestUsage,
)
from ._generated.program import (
    DiscoveryPlugin,
    Document,
    Location,
    Program,
    ProgramError,
    Question,
)
from .options import (
    Asked,
    RuleExamplesOptions,
    Settings,
    TestCaseOptions,
    TestCasesOptions,
    TestEvaluationsOptions,
    TestPruneOptions,
    TestRefreshOptions,
    TestRunOptions,
    TestSuitesOptions,
)


class LlmlintTestError(ProgramError):
    """Why llmlint-test gave no answer: its own message, and the code it exited with."""


_LLMLINT_TEST = Program(
    name="llmlint-test",
    variable="LLMLINT_TEST_BIN",
    distribution="llmlint-test-cli",
    refusal=LlmlintTestError,
)


def _question[Answer: Document](
    command: Sequence[str], document: type[Answer], options: type[Asked]
) -> Question[Answer]:
    # A question reads its options for their names alone, and llmlint-test's are not llmlint's.
    return Question(command=command, document=document, options=cast("type[Location]", options))


_EXAMPLES = _question(("examples",), RuleExamples, RuleExamplesOptions)
_SUITES = _question(("history", "suites"), TestSuites, TestSuitesOptions)
_SUITE = _question(("history", "suite"), TestSuite, Settings)
_CASES = _question(("history", "cases"), TestCases, TestCasesOptions)
_CASE = _question(("history", "case"), TestCase, TestCaseOptions)
_EVALUATIONS = _question(("history", "evaluations"), TestEvaluations, TestEvaluationsOptions)
_RUN = _question(("history", "run"), TestLint, TestRunOptions)
_DIFF = _question(("history", "diff"), TestLint, Settings)
_CONVERSATION = _question(("history", "conversation"), TestLint, Settings)
_REFRESH = _question(("history", "refresh"), TestRefresh, TestRefreshOptions)
_USAGE = _question(("history", "usage"), TestUsage, Settings)
_PRUNE = _question(("history", "prune"), TestPrune, TestPruneOptions)


def _texts(value: Sequence[str] | str | None) -> list[str]:
    match value:
        case None:
            return []
        case str():
            return [value]
        case _:
            return [*value]


def _named(
    directory: str | os.PathLike[str] | None, discovery: Sequence[DiscoveryPlugin] | None
) -> Iterator[str]:
    if directory is not None:
        yield f"history.dir={json.dumps(os.fspath(directory))}"
    if discovery is not None:
        yield f"history.discovery={json.dumps([asdict(plugin) for plugin in discovery])}"


async def _history[Answer: Document](
    question: Question[Answer], options: Settings, *operands: str | int
) -> Answer:
    """Ask about past suite runs.

    Two settings have a name of their own here and no flag. They are set last, and so win over
    the same in `set`.
    """
    given: Mapping[str, object] = options
    rest = {name: value for name, value in given.items() if name not in {"dir", "discovery"}}
    named = _named(options.get("dir"), options.get("discovery"))
    rest["set"] = [*_texts(options.get("set")), *named]
    return await _LLMLINT_TEST.ask(question, rest, *operands)


async def rule_examples(**options: Unpack[RuleExamplesOptions]) -> RuleExamples:
    """The verdicts a suite's cases expect, as examples of their rules.

    Refused where a case has none to give, naming it.
    """
    cases = _texts(options.pop("cases", None))
    return await _LLMLINT_TEST.ask(_EXAMPLES, options, *cases)


async def test_suites(**options: Unpack[TestSuitesOptions]) -> TestSuites:
    """A page of suite runs."""
    return await _history(_SUITES, options)


async def test_suite(suite: str, **options: Unpack[Settings]) -> TestSuite:
    """One suite run, with every case it ran."""
    return await _history(_SUITE, options, suite)


async def test_cases(**options: Unpack[TestCasesOptions]) -> TestCases:
    """A page of cases, by how each one's newest run went."""
    return await _history(_CASES, options)


async def test_case(name: str, **options: Unpack[TestCaseOptions]) -> TestCase:
    """One case and its runs."""
    return await _history(_CASE, options, name)


async def test_evaluations(**options: Unpack[TestEvaluationsOptions]) -> TestEvaluations:
    """Every time a test judged one rule."""
    return await _history(_EVALUATIONS, options)


async def test_run(
    suite: str | None = None, name: str | None = None, /, **options: Unpack[TestRunOptions]
) -> TestLint:
    """The lint run behind a case of a suite run, or the one a judge's `session` belongs to."""
    case = [each for each in (suite, name) if each is not None]
    return await _history(_RUN, options, *case)


async def test_diff(suite: str, name: str, **options: Unpack[Settings]) -> TestLint:
    """The change a case's lint run judged, with its text."""
    return await _history(_DIFF, options, suite, name)


async def test_conversation(
    suite: str, name: str, index: int, **options: Unpack[Settings]
) -> TestLint:
    """The whole transcript behind a verdict: conversation `index` of a case's lint run."""
    return await _history(_CONVERSATION, options, suite, name, index)


async def test_refresh(**options: Unpack[TestRefreshOptions]) -> TestRefresh:
    """Ask every discovery plugin, or one, for what is new, and say where each stands."""
    return await _history(_REFRESH, options)


async def test_usage(**options: Unpack[Settings]) -> TestUsage:
    """How much disk suite runs take, and whose they are."""
    return await _history(_USAGE, options)


async def test_prune(**options: Unpack[TestPruneOptions]) -> TestPrune:
    """Remove suite runs of this machine, or without `yes` count what that would remove."""
    return await _history(_PRUNE, options)
