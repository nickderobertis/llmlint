"""What each question can be asked with, by the names the command line has for them."""

from __future__ import annotations

import os
from collections.abc import Sequence
from typing import Literal, TypedDict

from ._generated.documents import Outcome
from ._generated.program import Location, Settings


class RuleSetOptions(Location, total=False):
    """Which rules to list."""

    config: Sequence[str | os.PathLike[str]] | str | None
    """The config files to read, in place of those found from `cwd`."""


class SourceFilter(TypedDict, total=False):
    """Which source of history to keep to."""

    discovered_by: str | None
    """`local`, this machine's own history, or the name of a discovery plugin."""


class RunFilters(SourceFilter, total=False):
    """Which runs count."""

    repository: Sequence[str] | str | None
    """Any of these repositories, as `host/owner/name`."""
    label: Sequence[str] | str | None
    """Runs carrying every one of these labels, as `KEY=VALUE`."""
    session: str | None
    """Runs this oneharness session judged in, by its name or a record's id."""
    search: str | None
    """What holds this text, in any letter case."""
    since: str | None
    """From this day or UTC moment on. With neither this nor `until`, the last 90 days."""
    until: str | None
    """Up to and including this day or UTC moment."""


class OutcomeFilter(TypedDict, total=False):
    """Which outcomes count."""

    outcome: Sequence[Outcome] | Outcome | None
    """Rules that came out any of these ways."""


class EvaluationFilters(OutcomeFilter, total=False):
    """Which evaluations count."""

    source: Sequence[str] | str | None
    """Rules any of these files declares, by its id."""
    rule: Sequence[str] | str | None
    """Any of these rules, by id or name."""


class Page(TypedDict, total=False):
    """Which page of a list to give."""

    cursor: str | None
    """The `next_cursor` of the page before."""
    limit: int | None
    """At most this many; 100 when left out."""


class HistoryOverviewOptions(Settings, RunFilters, EvaluationFilters, total=False):
    """What `history_overview` takes."""


class HistoryRunsOptions(Settings, RunFilters, EvaluationFilters, Page, total=False):
    """What `history_runs` takes."""

    sort: Literal["newest", "oldest", "failed"] | None


class HistoryRulesOptions(Settings, RunFilters, EvaluationFilters, Page, total=False):
    """What `history_rules` takes."""

    sort: Literal["newest", "name", "failed", "evaluated"] | None


class HistoryRuleOptions(Settings, RunFilters, OutcomeFilter, Page, total=False):
    """What `history_rule` takes."""

    sort: Literal["newest", "oldest"] | None


class HistoryRefreshOptions(Settings, SourceFilter, total=False):
    """What `history_refresh` takes."""


class HistoryPruneOptions(Settings, total=False):
    """Which runs to remove: exactly one of `before`, `keep` and `run`."""

    before: str | None
    """Runs before this day or UTC moment."""
    keep: int | None
    """All but the newest this many of each repository."""
    run: Sequence[str] | str | None
    """These runs, by id."""
    repository: str | None
    """Only this repository's runs."""
    yes: bool
    """Remove them. Without it they are only counted."""
