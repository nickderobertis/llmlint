"""One function for each question llmlint answers about rules and their history."""

from __future__ import annotations

from typing import Unpack

from ._generated.documents import (
    HistoryConversation,
    HistoryDiff,
    HistoryList,
    HistoryOverview,
    HistoryPrune,
    HistoryRefresh,
    HistoryRule,
    HistoryRules,
    HistoryRun,
    HistoryUsage,
    RuleSet,
)
from ._generated.program import Program, ProgramError, Question, Settings
from .options import (
    HistoryOverviewOptions,
    HistoryPruneOptions,
    HistoryRefreshOptions,
    HistoryRuleOptions,
    HistoryRulesOptions,
    HistoryRunsOptions,
    RuleSetOptions,
)


class LlmlintError(ProgramError):
    """Why llmlint gave no answer: its own message, and the code it exited with."""


_LLMLINT = Program(
    name="llmlint", variable="LLMLINT_BIN", distribution="llmlint-cli", refusal=LlmlintError
)

_RULE_SET = Question(command=("rules", "--all"), document=RuleSet, options=RuleSetOptions)
_OVERVIEW = Question(
    command=("history", "overview"), document=HistoryOverview, options=HistoryOverviewOptions
)
_RUNS = Question(command=("history", "runs"), document=HistoryList, options=HistoryRunsOptions)
_RUN = Question(command=("history", "run"), document=HistoryRun, options=Settings)
_DIFF = Question(command=("history", "diff"), document=HistoryDiff, options=Settings)
_CONVERSATION = Question(
    command=("history", "conversation"), document=HistoryConversation, options=Settings
)
_RULES = Question(command=("history", "rules"), document=HistoryRules, options=HistoryRulesOptions)
_RULE = Question(command=("history", "rule"), document=HistoryRule, options=HistoryRuleOptions)
_REFRESH = Question(
    command=("history", "refresh"), document=HistoryRefresh, options=HistoryRefreshOptions
)
_USAGE = Question(command=("history", "usage"), document=HistoryUsage, options=Settings)
_PRUNE = Question(command=("history", "prune"), document=HistoryPrune, options=HistoryPruneOptions)


async def rule_set(**options: Unpack[RuleSetOptions]) -> RuleSet:
    """Every rule the configs in force in a directory declare, judged yet or not."""
    return await _LLMLINT.ask(_RULE_SET, options)


async def history_overview(**options: Unpack[HistoryOverviewOptions]) -> HistoryOverview:
    """Every repository recorded, and what its runs add up to."""
    return await _LLMLINT.ask(_OVERVIEW, options)


async def history_runs(**options: Unpack[HistoryRunsOptions]) -> HistoryList:
    """A page of runs."""
    return await _LLMLINT.ask(_RUNS, options)


async def history_run(run: str, **options: Unpack[Settings]) -> HistoryRun:
    """One run whole, by its id or `latest`."""
    return await _LLMLINT.ask(_RUN, options, run)


async def history_diff(run: str, **options: Unpack[Settings]) -> HistoryDiff:
    """The change one run judged, with its text."""
    return await _LLMLINT.ask(_DIFF, options, run)


async def history_conversation(
    run: str, index: int, **options: Unpack[Settings]
) -> HistoryConversation:
    """The whole transcript behind a verdict: conversation `index` of a run, as its records."""
    return await _LLMLINT.ask(_CONVERSATION, options, run, index)


async def history_rules(**options: Unpack[HistoryRulesOptions]) -> HistoryRules:
    """A page of rules, with how each has fared."""
    return await _LLMLINT.ask(_RULES, options)


async def history_rule(rule: str, **options: Unpack[HistoryRuleOptions]) -> HistoryRule:
    """One rule's history, by its id, or its name where only one rule has it."""
    return await _LLMLINT.ask(_RULE, options, rule)


async def history_refresh(**options: Unpack[HistoryRefreshOptions]) -> HistoryRefresh:
    """Ask every discovery plugin, or one, for what is new, and say where each stands."""
    return await _LLMLINT.ask(_REFRESH, options)


async def history_usage(**options: Unpack[Settings]) -> HistoryUsage:
    """How much disk the history takes, and whose runs take it."""
    return await _LLMLINT.ask(_USAGE, options)


async def history_prune(**options: Unpack[HistoryPruneOptions]) -> HistoryPrune:
    """Remove runs of this machine, or without `yes` count what that would remove."""
    return await _LLMLINT.ask(_PRUNE, options)
