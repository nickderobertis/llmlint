"""What each question can be asked with, by the names the command line has for them."""

from __future__ import annotations

import os
from collections.abc import Sequence
from typing import Literal, Required, TypedDict

from ._generated.program import DiscoveryPlugin


class Asked(TypedDict, total=False):
    """What every question takes."""

    program: str | os.PathLike[str] | None
    """The llmlint-test to run, by path or by its name on `PATH`."""
    set: Sequence[str] | str | None
    """Any setting as `path=value`, above the environment and the settings files."""


class Settings(Asked, total=False):
    """What every question about past suite runs takes."""

    dir: str | os.PathLike[str] | None
    """The history directory, above the environment, the user-level file and `set`."""
    discovery: Sequence[DiscoveryPlugin] | None
    """The discovery plugins to answer over, above the environment, the user-level file and
    `set`; empty for `local` alone."""
    refresh: bool
    """Ask the discovery plugins for what is new first."""


class RuleExamplesOptions(Asked, total=False):
    """Which cases to make examples of, and of which rules."""

    cwd: str | os.PathLike[str] | None
    """The directory of the suite, inside its repository."""
    config: str | os.PathLike[str] | None
    """The settings file, in place of the `llmlint-test.yaml` in `cwd`."""
    cases: Sequence[str] | str | None
    """Any of these cases, by name or by a glob over names."""
    rule: Sequence[str] | str | None
    """Any of these rules, by name."""


class SourceFilter(TypedDict, total=False):
    """Which source of suite runs to keep to."""

    discovered_by: str | None
    """`local`, this machine's own suite runs, or the name of a discovery plugin."""


class CaseFilters(SourceFilter, total=False):
    """Which runs of cases count."""

    status: Sequence[str] | str | None
    """Those that ended any of these ways: `passed`, `failed`, `refused` or `errored`."""
    as_expected: Literal["yes", "no"] | None
    """Those that answered as expected, or those that did not."""
    since: str | None
    """From this day or UTC moment on."""
    until: str | None
    """Up to and including this day or UTC moment."""


class ListFilters(CaseFilters, total=False):
    """What a list over every repository is narrowed by."""

    repository: Sequence[str] | str | None
    """Any of these repositories, as `host/owner/name`, or by directory where one has no hosted
    `origin`."""
    search: str | None
    """What holds this text, in any letter case."""


class Page(TypedDict, total=False):
    """Which page of a list to give."""

    cursor: str | None
    """The `next_cursor` of the page before."""
    limit: int | None
    """At most this many; 100 when left out."""


class TestSuitesOptions(Settings, ListFilters, Page, total=False):
    """What `test_suites` takes."""

    rule: Sequence[str] | str | None
    """Those with a case that expects something of any of these rules, by id or name."""
    sort: Literal["newest", "oldest", "unexpected"] | None


class TestCasesOptions(Settings, ListFilters, Page, total=False):
    """What `test_cases` takes."""

    rule: Sequence[str] | str | None
    """Cases that expect something of any of these rules, by id or name."""
    sort: Literal["unexpected", "newest", "oldest", "name"] | None


class TestCaseOptions(Settings, CaseFilters, Page, total=False):
    """What `test_case` takes."""

    repository: str | None
    """The case's repository, where two have a case of the name."""
    sort: Literal["newest", "oldest"] | None


class TestEvaluationsOptions(Settings, ListFilters, Page, total=False):
    """What `test_evaluations` takes."""

    rule: Required[str]
    """The rule, by its id, or by its name where only one rule has it."""
    sort: Literal["newest", "oldest"] | None


class TestRunOptions(Settings, total=False):
    """What `test_run` takes in place of a case."""

    session: str | None
    """The oneharness session a judge answered in, by its name or a record's id."""


class TestRefreshOptions(Settings, SourceFilter, total=False):
    """What `test_refresh` takes."""


class TestPruneOptions(Settings, total=False):
    """Which suite runs to remove: exactly one of `before`, `keep` and `suite`."""

    before: str | None
    """Suite runs before this day or UTC moment."""
    keep: int | None
    """All but the newest this many of each repository."""
    suite: Sequence[str] | str | None
    """These suite runs, by id."""
    repository: str | None
    """Only this repository's."""
    yes: bool
    """Remove them. Without it they are only counted."""
