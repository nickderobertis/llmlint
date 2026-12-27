"""Generated from the tool's schema bundle. Do not edit."""

from __future__ import annotations

from typing import Annotated, Literal

from pydantic import BeforeValidator, Field, JsonValue

from .program import Document, no_boolean

__all__ = [
    'Agent',
    'CaseConversation',
    'CaseRow',
    'CaseRun',
    'CaseRunInSuite',
    'CaseStatus',
    'CommandName',
    'CommitId',
    'Conversation',
    'ConversationState',
    'Counts',
    'DeclaredVersion',
    'DiffFacts',
    'DiffFile',
    'Digest',
    'Directory',
    'DiscoveredBy',
    'DiscoveredUsage',
    'Discovery',
    'DiscoveryCursor',
    'DiscoveryError',
    'DiscoveryErrorKind',
    'DiscoveryName',
    'DiscoveryReason',
    'DiscoveryState',
    'Example',
    'Expectation',
    'ExpectationAt',
    'ExpectationRationale',
    'ExpectationRelevant',
    'ExpectationResult',
    'FieldName',
    'FilePath',
    'Glob',
    'HarnessName',
    'HistoryConversation',
    'HistoryDiff',
    'HistoryRecordId',
    'HistoryRun',
    'Judge',
    'JudgeOutcome',
    'LabelValue',
    'LintPart',
    'LintUnavailable',
    'LlmlintConversation',
    'LlmlintDiff',
    'LlmlintRun',
    'ModelName',
    'Outcome',
    'PageCursor',
    'Place',
    'Position',
    'ProjectId',
    'RecentCase',
    'Recorded',
    'Relevance',
    'RepositoryId',
    'RepositoryTestUsage',
    'Revision',
    'RuleDefinition',
    'RuleEvaluation',
    'RuleExamples',
    'RuleFiles',
    'RuleId',
    'RuleOutcome',
    'RuleOverride',
    'RuleRef',
    'RuleSet',
    'RuleVersion',
    'RunId',
    'SessionId',
    'Side',
    'SkipReason',
    'Source',
    'SourceId',
    'SourceKind',
    'SuiteId',
    'SuiteRow',
    'TestCase',
    'TestCases',
    'TestDiscovered',
    'TestDiscoveryAnswer',
    'TestDiscoveryRefusal',
    'TestDiscoveryRequest',
    'TestDiscoveryRequestDiscover',
    'TestDiscoveryRequestRead',
    'TestEvaluation',
    'TestEvaluations',
    'TestLint',
    'TestPrune',
    'TestRead',
    'TestRefresh',
    'TestSuite',
    'TestSuites',
    'TestUsage',
    'Timestamp',
    'ToolVersion',
    'Unavailable',
    'Url',
    'VariableName',
    'Verdict',
    'VersionPin',
    'Violation',
    'Votes',
    'Wording',
]


type RuleId = Annotated[str, Field(pattern='^[^\\r\\n]*#[A-Za-z][A-Za-z0-9_]*$')]
"""A rule's id: the id of the source that declares it, `#`, and its name.
One definition is one rule in every repository that uses it. Nothing
stands before the `#` where the source was never recorded."""


type Verdict = Literal['pass', 'fail']
"""A rule's verdict.
- `pass`: The rule held.
- `fail`: The rule was violated."""


type RepositoryId = Annotated[str, Field(pattern='^[^/\\s]+(?:/[^/\\s]+){2,}$')]
"""A hosted repository, as `host/owner/name`. An owner may itself be nested
(`host/group/team/name`)."""


type Url = Annotated[str, Field(pattern='^https?://\\S+$')]
"""A web address a person can open."""


type FilePath = Annotated[str, Field(pattern='\\S')]
"""A file's path as it was recorded: never blank, and otherwise unchecked,
since a file may have any name and a judge may misname one."""


class Position(Document):
    """One end of a place."""
    line: Annotated[int, Field(ge=0)]
    """Counted from 1."""
    column: Annotated[int, Field(ge=0)] | None
    """Counted from 1; `null` when the place is whole lines."""


type Side = Literal['after', 'before']
"""Which side of a change a place is on.
- `after`: The file as the change left it.
- `before`: The file before the change: removed lines."""


class Place(Document):
    """A place in a commit's change."""
    path: Annotated[str, Field(pattern='^(?:(?:\\.(?:/\\.?)*/)?(?:[^/\\\\.]|[^/\\\\.][^/\\\\:][^/\\\\]*|\\.[^/\\\\.:][^/\\\\]*|\\.\\.[^/\\\\]+)(?:/(?:[^/\\\\.][^/\\\\]*|\\.(?:[^/\\\\.][^/\\\\]*|\\.[^/\\\\]+)?)?)*)$')]
    start: Position
    end: Position
    side: Side
    text: str
    """What stands there, read from the commit and never written by a person."""


class Example(Document):
    """One case and what its expectations say of one rule, for showing the rule by."""
    rule_id: RuleId | None
    """The rule's id; `null` for a rule no config declares."""
    rule: Annotated[str, Field(pattern='^(?:[A-Za-z][A-Za-z0-9_]*)$')]
    """The rule's name."""
    verdict: Verdict
    """What the rule should say of the change."""
    case: Annotated[str, Field(pattern='\\S')]
    """The case's name."""
    subject: str | None
    """The commit's subject line."""
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    commit: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')]
    base: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')] | None
    """The commit's parent; `null` for a root commit."""
    pull_request: Annotated[int, Field(ge=1)] | None
    """The pull request whose history holds the commit, where the case names one."""
    url: Url | None
    """Where a person can read the commit."""
    files: list[FilePath]
    """The paths the commit changed."""
    patch: str
    """The commit's own change, as a diff."""
    at: list[Place]
    """Where the case expects the rule to be violated, empty when it says
    nothing."""
    rationales: list[Annotated[str, Field(pattern='\\S')]]
    """What the case expects the rule's rationale to say, empty when it says
    nothing."""


class RuleExamples(Document):
    """Passing and failing examples of rules, complete on its own."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    examples: list[Example]


type DiscoveryName = Annotated[str, Field(pattern='^[^\\r\\n]+$')]
"""The name a discovery plugin is registered under."""


type DiscoveryState = Literal['ok', 'unavailable']
"""Whether a discovery plugin answered."""


type DiscoveryReason = Literal['not-yet-reached', 'not-started', 'crashed', 'timed-out', 'invalid-answer', 'unsupported-version', 'config', 'auth', 'rate-limited', 'unavailable']
"""Why a discovery plugin is unavailable.
- `not-yet-reached`: It has not been asked yet.
- `not-started`: Its program could not be started.
- `crashed`: It ended without answering.
- `timed-out`: It did not answer in time.
- `invalid-answer`: Its answer was not the document it was asked for.
- `unsupported-version`: It speaks a `schema_version` that is not read here.
- `config`: It answered that its configuration is wrong.
- `auth`: It answered that it was refused access.
- `rate-limited`: It answered that it must wait.
- `unavailable`: It answered that what it reads from is unavailable."""


type VariableName = Annotated[str, Field(pattern='^[^=\\s\\x00]+$')]
"""An environment variable's name."""


type Timestamp = Annotated[str, Field(pattern='^(?:[0-9]{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12][0-9]|3[01])|(?:0[469]|11)-(?:0[1-9]|[12][0-9]|30)|02-(?:0[1-9]|1[0-9]|2[0-8]))|(?:[0-9]{2}(?:0[48]|[2468][048]|[13579][26])|(?:[02468][048]|[13579][26])00)-02-29)T(?:[01][0-9]|2[0-3]):[0-5][0-9]:(?:[0-5][0-9]|60)(?:\\.[0-9]+)?Z$')]
"""A moment, as RFC 3339 in UTC (`2026-07-04T15:30:00Z`)."""


class Discovery(Document):
    """One registered discovery plugin: a program supplying history from somewhere
    other than this machine's files. It never holds the plugin's own error text
    or a variable's value."""
    name: DiscoveryName
    """The name it is registered under."""
    state: DiscoveryState
    reason: DiscoveryReason | None
    """Why it is unavailable; `null` when `ok`."""
    retry_after_seconds: Annotated[int, Field(ge=0)] | None
    """How long it asked to be left alone."""
    missing_env: list[VariableName]
    """The names of the variables its entry asks for that are not set."""
    last_reached: Timestamp | None
    """When it last answered; `null` if never."""
    more: bool
    """Whether the last refresh stopped with more to fetch."""


type SuiteId = Annotated[str, Field(pattern='^\\S+$')]
"""The id of one suite run."""


type Directory = Annotated[str, Field(pattern='^(?:/|[A-Za-z]:[/\\\\]|\\\\\\\\)')]
"""A directory's absolute path, on whichever platform recorded it."""


type ToolVersion = Annotated[str, Field(pattern='^[0-9]+\\.[0-9]+\\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?$')]
"""A released tool's version (`0.5.0`)."""


type LabelValue = Annotated[str, Field(pattern='^[^\\x00-\\x1f\\x7f-\\x9f]{1,256}$')]
"""A label's value: 1 to 256 characters, none of them a control character."""


type DiscoveredBy = Literal['local'] | DiscoveryName
"""Where a row came from: `local`, this machine's own history, or the name of the discovery plugin it came through."""


class SuiteRow(Document):
    """One execution of llmlint-test."""
    id: SuiteId
    started: Timestamp
    finished: Timestamp | None
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    directory: Directory | None
    """The directory it ran in."""
    tool_version: ToolVersion
    """llmlint-test's version."""
    llmlint_version: ToolVersion | None
    harness_labels: dict[Annotated[str, Field(pattern='^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$')], LabelValue]
    """The labels the harness's own history holds for it."""
    case_count: Annotated[int, Field(ge=0)]
    """How many cases it ran. A `test-suite` holds the cases themselves too, as
    `cases`."""
    passed_count: Annotated[int, Field(ge=0)]
    """How many of them answered as expected."""
    discovered_by: DiscoveredBy
    """The discovery plugin it came through, `local` being this machine's own
    history. llmlint-test writes the registered name over whatever a
    `test-discovery-answer` gives."""


type PageCursor = Annotated[str, Field(pattern='\\S')]
"""Where a page starts: given back as it came, and read by nothing else."""


class TestSuites(Document):
    """A page of suite runs, newest first."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    discovery: list[Discovery]
    rows: list[SuiteRow]
    next_cursor: PageCursor | None
    """Asks for the next page; `null` on the last."""
    total: Annotated[int, Field(ge=0)]
    """How many rows every page holds together."""


type CaseStatus = Annotated[str, Field(pattern='^[a-z]+(?:-[a-z]+)*$')]
"""llmlint-test's own word for how a case ended (`passed`, `errored`): shown,
never interpreted. A later llmlint-test may use others, which is no change
to this document's shape."""


type RunId = Annotated[str, Field(pattern='^\\S+$')]
"""The id of one llmlint run."""


type ConversationState = Literal['recorded', 'not-recorded']
"""Whether the harness kept a conversation."""


class CaseConversation(Document):
    """One conversation of a case's lint run, briefly."""
    index: Annotated[int, Field(ge=0)]
    """Which of the lint run's `conversations`, from 0."""
    rules: list[RuleId]
    """The rules judged in it."""
    state: ConversationState


type SourceId = Annotated[str, Field(pattern='^(?:[^/:\\s]+(?::[0-9]+)?(?:/[^/\\r\\n]+){3,}|(?:https?|file)://[^\\r\\n]+|[a-z0-9-]+:(?:/|[A-Za-z]:[/\\\\]|\\\\\\\\)[^\\r\\n]*)$')]
"""The id of a file that declares rules: `host/owner/name/path` where the file
lives in a hosted repository, whether it was read from a checkout or from a
plugin address naming that repository; else the plugin address without its
pin; else `local:` and the absolute path. A file on the machine a discovery
plugin reads has the name that plugin is registered under in place of `local`."""


type SourceKind = Literal['plugin', 'file']
"""What kind of file declares a rule.
- `plugin`: A shared rule set a config names under `plugins`.
- `file`: A config file."""


type Revision = Annotated[str, Field(pattern='^\\S+$')]
"""What a file was read at: a commit, a branch or a tag."""


type DeclaredVersion = Annotated[str, Field(pattern='^[0-9]+(?:\\.[0-9]+){0,2}$')]
"""The version a rule set declares: 1 to 3 numbers (`2`, `2.1`, `2.1.0`)."""


type VersionPin = Annotated[str, Field(pattern='^[0-9]+(?:\\.[0-9]+){0,2}$')]
"""The version of a rule set a config asks for: the leading numbers of the ones
it takes (the `1` of `…@1`)."""


class Source(Document):
    """The file that declares a rule."""
    id: SourceId
    kind: SourceKind
    repository: RepositoryId | None
    """The hosted repository, as `host/owner/name`."""
    path: FilePath | None
    """The file's path: in its repository, else on its machine."""
    ref: Revision | None
    """The commit, branch or tag the file was read at."""
    version: DeclaredVersion | None
    """The version the file declares."""
    pin: VersionPin | None
    """The version the config asked for (the `1` of `…@1`)."""
    url: Url | None
    """Where a person can read the file."""


class RuleRef(Document):
    """A rule, as a test names it."""
    id: RuleId | None
    """The rule's id, which joins its tests to its history; `null` for a rule no
    config declares."""
    name: Annotated[str, Field(pattern='^(?:[A-Za-z][A-Za-z0-9_]*)$')]
    source: Source | None
    """The file that declares it."""
    url: Url | None
    """Where a person can read it."""


type Outcome = Literal['pass', 'fail', 'not_relevant', 'skipped', 'ignored', 'errored']
"""How a rule came out of a run.
- `pass`: Judged, and it held.
- `fail`: Judged, and it was violated.
- `not_relevant`: It does not apply to the change.
- `skipped`: No file it covers was in the run.
- `ignored`: Every file it covers is suppressed by an ignore directive.
- `errored`: No usable verdict came back."""


class Violation(Document):
    """One place a rule was violated, as the judge reported it."""
    file: FilePath | None
    """The file, relative to the run's directory."""
    line: Annotated[int, Field(ge=0)] | None
    """The first line, counted from 1."""
    end_line: Annotated[int, Field(ge=0)] | None
    """The last line, where the violation spans several."""
    message: str | None
    """What is wrong there."""


class ExpectationResult(Document):
    """The verdict."""
    rule: RuleRef
    met: bool | None
    """Whether it held; `null` when the case ended before it was decided."""
    actual: Outcome | None
    """The outcome llmlint gave the rule."""
    rationale: str | None
    """The rationale llmlint gave."""
    violations: list[Violation]
    """The violations llmlint gave."""
    reason: str | None
    """Why it did or did not hold."""
    cited: list[Place]
    """Every place llmlint named, for `at` alone."""
    kind: Literal['result']
    expected: Verdict


class ExpectationRelevant(Document):
    """Whether the rule applies at all."""
    rule: RuleRef
    met: bool | None
    """Whether it held; `null` when the case ended before it was decided."""
    actual: Outcome | None
    """The outcome llmlint gave the rule."""
    rationale: str | None
    """The rationale llmlint gave."""
    violations: list[Violation]
    """The violations llmlint gave."""
    reason: str | None
    """Why it did or did not hold."""
    cited: list[Place]
    """Every place llmlint named, for `at` alone."""
    kind: Literal['relevant']
    expected: bool


class ExpectationRationale(Document):
    """What its rationale says."""
    rule: RuleRef
    met: bool | None
    """Whether it held; `null` when the case ended before it was decided."""
    actual: Outcome | None
    """The outcome llmlint gave the rule."""
    rationale: str | None
    """The rationale llmlint gave."""
    violations: list[Violation]
    """The violations llmlint gave."""
    reason: str | None
    """Why it did or did not hold."""
    cited: list[Place]
    """Every place llmlint named, for `at` alone."""
    kind: Literal['rationale']
    expected: Annotated[str, Field(pattern='\\S')]


class ExpectationAt(Document):
    """Where it is violated."""
    rule: RuleRef
    met: bool | None
    """Whether it held; `null` when the case ended before it was decided."""
    actual: Outcome | None
    """The outcome llmlint gave the rule."""
    rationale: str | None
    """The rationale llmlint gave."""
    violations: list[Violation]
    """The violations llmlint gave."""
    reason: str | None
    """Why it did or did not hold."""
    cited: list[Place]
    """Every place llmlint named, for `at` alone."""
    kind: Literal['at']
    expected: Place


type Expectation = ExpectationResult | ExpectationRelevant | ExpectationRationale | ExpectationAt
"""One expectation of a case, and what llmlint said."""


class CaseRun(Document):
    """One case, as one suite run ran it."""
    name: Annotated[str, Field(pattern='\\S')]
    subject: str | None
    """The commit's subject line."""
    commit: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')]
    base: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')] | None
    """The commit's parent; `null` for a root commit."""
    pull_request: Annotated[int, Field(ge=1)] | None
    """The pull request whose history holds the commit, where the case names one."""
    url: Url | None
    """Where a person can read the commit."""
    status: CaseStatus
    """llmlint-test's own word for how it ended: shown, never interpreted."""
    reason: str | None
    """Why it ended without the result its status implies, as the report says
    it; `null` when there is nothing to say."""
    passed: bool
    """Whether it answered as expected."""
    seconds: float
    lint_run: RunId | None
    """The id of its llmlint run; `null` where llmlint never ran."""
    conversations: list[CaseConversation]
    expectations: list[Expectation]


class TestSuite(Document):
    """One suite run, with every case it ran."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    id: SuiteId
    started: Timestamp
    finished: Timestamp | None
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    directory: Directory | None
    """The directory it ran in."""
    tool_version: ToolVersion
    """llmlint-test's version."""
    llmlint_version: ToolVersion | None
    harness_labels: dict[Annotated[str, Field(pattern='^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$')], LabelValue]
    """The labels the harness's own history holds for it."""
    case_count: Annotated[int, Field(ge=0)]
    """How many cases it ran. A `test-suite` holds the cases themselves too, as
    `cases`."""
    passed_count: Annotated[int, Field(ge=0)]
    """How many of them answered as expected."""
    discovered_by: DiscoveredBy
    """The discovery plugin it came through, `local` being this machine's own
    history. llmlint-test writes the registered name over whatever a
    `test-discovery-answer` gives."""
    cases: list[CaseRun]
    """Every case it ran, in the order it ran them; `case_count` is how many."""


class RecentCase(Document):
    """One run of a case, briefly."""
    suite: SuiteId
    """The suite run's id."""
    timestamp: Timestamp
    status: CaseStatus
    """llmlint-test's own word for how it ended: shown, never interpreted."""
    passed: bool


class CaseRow(Document):
    """One case and how it has fared."""
    name: Annotated[str, Field(pattern='\\S')]
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    subject: str | None
    """The commit's subject line."""
    commit: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')]
    base: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')] | None
    """The commit's parent; `null` for a root commit."""
    pull_request: Annotated[int, Field(ge=1)] | None
    """The pull request whose history holds the commit, where the case names one."""
    url: Url | None
    """Where a person can read the commit."""
    rules: list[RuleRef]
    """The rules it expects something of."""
    status: CaseStatus
    """How its latest run ended, in llmlint-test's own word: shown, never
    interpreted."""
    passed: bool
    """Whether its latest run answered as expected."""
    last_run: Timestamp
    """When its latest run was."""
    recent: list[RecentCase]
    """Its newest 20 runs, oldest first."""


class TestCases(Document):
    """A page of cases, with how each has fared."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    discovery: list[Discovery]
    rows: list[CaseRow]
    next_cursor: PageCursor | None
    """Asks for the next page; `null` on the last."""
    total: Annotated[int, Field(ge=0)]
    """How many rows every page holds together."""


class CaseRunInSuite(Document):
    """One run of one case, with the suite run it was part of."""
    suite: SuiteId
    """The suite run's id."""
    timestamp: Timestamp
    name: Annotated[str, Field(pattern='\\S')]
    subject: str | None
    """The commit's subject line."""
    commit: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')]
    base: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')] | None
    """The commit's parent; `null` for a root commit."""
    pull_request: Annotated[int, Field(ge=1)] | None
    """The pull request whose history holds the commit, where the case names one."""
    url: Url | None
    """Where a person can read the commit."""
    status: CaseStatus
    """llmlint-test's own word for how it ended: shown, never interpreted."""
    reason: str | None
    """Why it ended without the result its status implies, as the report says
    it; `null` when there is nothing to say."""
    passed: bool
    """Whether it answered as expected."""
    seconds: float
    lint_run: RunId | None
    """The id of its llmlint run; `null` where llmlint never ran."""
    conversations: list[CaseConversation]
    expectations: list[Expectation]


class TestCase(Document):
    """One case and a page of its runs, newest first."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    discovery: list[Discovery]
    name: Annotated[str, Field(pattern='\\S')]
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    subject: str | None
    """The commit's subject line."""
    commit: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')]
    base: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')] | None
    """The commit's parent; `null` for a root commit."""
    pull_request: Annotated[int, Field(ge=1)] | None
    """The pull request whose history holds the commit, where the case names one."""
    url: Url | None
    """Where a person can read the commit."""
    rules: list[RuleRef]
    """The rules it expects something of."""
    status: CaseStatus
    """How its latest run ended, in llmlint-test's own word: shown, never
    interpreted."""
    passed: bool
    """Whether its latest run answered as expected."""
    last_run: Timestamp
    """When its latest run was."""
    recent: list[RecentCase]
    """Its newest 20 runs, oldest first."""
    runs: list[CaseRunInSuite]
    next_cursor: PageCursor | None
    """Asks for the next page of `runs`; `null` on the last."""
    total: Annotated[int, Field(ge=0)]
    """How many `runs` every page holds together."""


type Digest = Annotated[str, Field(pattern='^[0-9a-f]{64}$')]
"""The SHA-256, in lowercase hexadecimal, of what a judge is told of a rule:
two evaluations with one digest judged the same wording."""


class RuleVersion(Document):
    """One wording a rule has had."""
    digest: Digest
    description: str
    first_seen: Timestamp
    last_seen: Timestamp


class Counts(Document):
    """How many times each outcome occurred."""
    pass_: Annotated[int, Field(ge=0)] = Field(alias='pass')
    fail: Annotated[int, Field(ge=0)]
    not_relevant: Annotated[int, Field(ge=0)]
    skipped: Annotated[int, Field(ge=0)]
    ignored: Annotated[int, Field(ge=0)]
    errored: Annotated[int, Field(ge=0)]


class TestEvaluation(Document):
    """One time a test judged a rule."""
    suite: SuiteId
    """The suite run's id."""
    case: Annotated[str, Field(pattern='\\S')]
    """The case's name."""
    timestamp: Timestamp
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    commit: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')]
    url: Url | None
    """Where a person can read the commit."""
    files: list[FilePath]
    """The paths the commit changed."""
    outcome: Outcome
    rationale: str | None
    violations: list[Violation]
    definition_digest: Digest | None
    """Which wording was judged."""


class TestEvaluations(Document):
    """Every time a test judged one rule: a page of them, newest first."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    discovery: list[Discovery]
    rule: RuleRef
    versions: list[RuleVersion]
    """Its wordings, newest first."""
    counts: Counts
    evaluations: list[TestEvaluation]
    next_cursor: PageCursor | None
    """Asks for the next page of `evaluations`; `null` on the last."""
    total: Annotated[int, Field(ge=0)]
    """How many `evaluations` every page holds together."""


type LintPart = Literal['run', 'diff', 'conversation']
"""What part of a case's lint run to read.
- `run`: The run itself.
- `diff`: Its diff.
- `conversation`: One of its conversations."""


type CommandName = Annotated[str, Field(pattern='^[a-z]+(?:-[a-z]+)*$')]
"""The llmlint command that ran, as typed (`lint`, `lint-config`). A later
llmlint may record others, which is no change to this document's shape."""


type CommitId = Annotated[str, Field(pattern='^(?:[0-9a-f]{40}|[0-9a-f]{64})$')]
"""A commit's full id, as git writes it: 40 (SHA-1) or 64 (SHA-256)
lowercase hexadecimal digits."""


class DiffFile(Document):
    """One file of a judged diff."""
    path: FilePath
    added: Annotated[int, Field(ge=0)] | None
    """Lines added; `null` where lines are not counted (a binary file)."""
    removed: Annotated[int, Field(ge=0)] | None
    """Lines removed; `null` where lines are not counted (a binary file)."""


class DiffFacts(Document):
    """The change a run judged."""
    base: CommitId | None
    """The commit the change is taken from."""
    head: CommitId | None
    """The commit judged; `null` when the working tree was."""
    base_url: Url | None
    head_url: Url | None
    compare_url: Url | None
    """Where a person can read the change."""
    files: list[DiffFile]
    patch: bool
    """Whether the diff's text is kept (`history-diff` gives it)."""


type Recorded = Literal['full', 'outcomes-only']
"""How much of a run was recorded.
- `full`: Everything these documents hold.
- `outcomes-only`: Its outcomes alone: an older llmlint recorded it."""


class Agent(Document):
    """An agent that judges rules."""
    name: str
    """The agent's name, `default` for the one a rule naming none gets."""
    framing: str
    """The reviewer context its prompt gives it, empty when it sets none."""


type Glob = Annotated[str, Field(pattern='\\S')]
"""A pattern that selects files by path."""


class RuleFiles(Document):
    """The globs that say which files a rule covers."""
    include: list[Glob]
    exclude: list[Glob]
    """Taken from what `include` selects."""


type Relevance = bool | str
"""When a rule should be evaluated. Mirrors the `description`/verdict split: a
boolean is resolved deterministically by llmlint, a string is a
natural-language condition the judge decides about the change first."""


type FieldName = Annotated[str, Field(pattern='^[a-z]+(?:_[a-z]+)*$')]
"""The name of a rule's field, as a config spells it (`judges`). A later
llmlint may give a rule others, which is no change to this document's
shape."""


class RuleOverride(Document):
    """One field of a rule that a config changed from what the rule's source says."""
    field: FieldName
    """The field's name, as a config spells it."""
    source: Source
    """The file that changed it."""
    line: Annotated[int, Field(ge=0)] | None
    """Where in that file, counted from 1."""
    url: Url | None
    """Where a person can read that line."""


class RuleDefinition(Document):
    """One rule, as the judge is given it."""
    id: RuleId
    name: str
    """The rule's name."""
    description: str
    """The invariant the judge evaluates."""
    agent: str
    """The name of the agent that judges it."""
    judges: Annotated[int, Field(ge=0)]
    """How many independent judges vote on it."""
    files: RuleFiles
    """The files it covers."""
    relevance: Relevance
    """`true` when it is always judged, `false` when never, else the condition
    the judge decides first."""
    rationale: bool
    """Whether the judge must give its reasoning."""
    require_line_attribution: bool
    """Whether every violation must name a file and a line."""
    source: Source
    """The file that declares it."""
    line: Annotated[int, Field(ge=0)] | None
    """Where in that file, counted from 1."""
    url: Url | None
    """Where a person can read that line."""
    overrides: list[RuleOverride]
    """The fields other configs changed, in the order they were applied."""
    digest: Digest


class RuleSet(Document):
    """The rules one repository is judged by, complete on its own."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    sources: list[Source]
    """Every file that declares or overrides one of the rules."""
    agents: list[Agent]
    rules: list[RuleDefinition]
    """The rules, in config order."""


class Votes(Document):
    """How the judges voted."""
    total: Annotated[int, Field(ge=0)]
    """How many voted."""
    hold: Annotated[int, Field(ge=0)]
    """How many found that the rule held."""


type JudgeOutcome = Literal['pass', 'fail', 'not_relevant']
"""What one judge found, in the words `Outcome` has for it.
- `pass`: The rule applies, and it held.
- `fail`: The rule applies, and it was violated.
- `not_relevant`: The rule does not apply to the change."""


class Judge(Document):
    """One judge's answer."""
    outcome: JudgeOutcome
    rationale: str | None
    violations: list[Violation]
    """What this judge reported, empty where only the rule's own were kept."""


type SkipReason = Literal['no-files', 'all-files-ignored', 'never-relevant']
"""Why no judge was asked about a rule.
- `no-files`: No file it covers was in the run.
- `all-files-ignored`: Every file it covers is suppressed by an ignore directive.
- `never-relevant`: Its config says it is never relevant."""


class RuleOutcome(Document):
    """How one rule came out of one run."""
    rule_id: RuleId
    outcome: Outcome
    rationale: str | None
    votes: Votes | None
    """`null` when no judge was asked."""
    judges: list[Judge]
    """Each judge's answer, empty where only the vote was kept."""
    violations: list[Violation]
    skip_reason: SkipReason | None
    """Why no judge was asked."""
    conversations: list[Annotated[int, Field(ge=0)]]
    """Where it was judged: indexes, from 0, into the run's `conversations`."""


type HarnessName = Annotated[str, Field(pattern='^\\S+$')]
"""A harness's name, as oneharness spells it (`claude-code`)."""


type ModelName = Annotated[str, Field(pattern='\\S')]
"""A model's name, as its harness spells it."""


type SessionId = Annotated[str, Field(pattern='^\\S+$')]
"""The harness's own id of a session."""


type ProjectId = Annotated[str, Field(pattern='\\S')]
"""The project the harness's history files a session under."""


type HistoryRecordId = Annotated[str, Field(pattern='^\\S+$')]
"""The id of one record in the harness's history."""


class Conversation(Document):
    """One session a judge held with a model."""
    rules: list[RuleId]
    """The rules judged in it."""
    harness: HarnessName | None
    model: ModelName | None
    session: SessionId | None
    """The harness's session id."""
    project: ProjectId | None
    """The project the harness's history files it under."""
    history_dir: Directory | None
    """The directory of that history."""
    history_ids: list[HistoryRecordId]
    """The records that history holds for it."""
    state: ConversationState


class HistoryRun(Document):
    """One run, with everything recorded about it."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    id: RunId
    timestamp: Timestamp
    command: CommandName
    llmlint_version: ToolVersion | None
    exit_code: int | None
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    directory: Directory | None
    """The directory it ran in."""
    counts: Counts
    diff: DiffFacts | None
    """The change it judged; `null` when it judged whole files, or when that was
    never recorded (`recorded` tells the two apart)."""
    labels: dict[Annotated[str, Field(pattern='^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$')], LabelValue]
    """The labels the caller gave the run."""
    harness_labels: dict[Annotated[str, Field(pattern='^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$')], LabelValue]
    """The labels the harness's own history holds for it."""
    recorded: Recorded
    discovered_by: DiscoveredBy
    """The discovery plugin it came through, `local` being this machine's own
    history. llmlint writes the registered name over whatever a
    `discovery-answer` gives."""
    rule_set: RuleSet | None
    """The rules it ran with."""
    outcomes: list[RuleOutcome]
    errors: list[str]
    """What kept judges from answering."""
    conversations: list[Conversation]


type LlmlintRun = HistoryRun
"""llmlint's own `history-run` document, as llmlint wrote it; `llmlint schema history-run` describes it."""


type Unavailable = Literal['not-recorded', 'missing', 'unreadable', 'unreachable']
"""Why something a run points to cannot be given.
- `not-recorded`: It was never recorded.
- `missing`: It was recorded, and is gone.
- `unreadable`: It is there, and cannot be read.
- `unreachable`: The discovery plugin that holds it did not answer."""


class HistoryDiff(Document):
    """The change one run judged, with its text."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    run: RunId
    """The run's id."""
    diff: DiffFacts | None
    """The change; `null` when the run judged no diff."""
    patch: str | None
    """The diff's text."""
    unavailable: Unavailable | None
    """Why there is no `patch`: `not-recorded` when there was a diff and its text
    was not kept. `null` when there is a `patch`, and when the run judged no
    diff at all, since then nothing is missing."""


type LlmlintDiff = HistoryDiff
"""llmlint's own `history-diff` document, as llmlint wrote it; `llmlint schema history-diff` describes it."""


class HistoryConversation(Document):
    """One conversation of one run, with its transcript."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    run: RunId
    """The run's id."""
    index: Annotated[int, Field(ge=0)]
    """Which of the run's `conversations`, from 0."""
    conversation: Conversation
    records: list[JsonValue] | None
    """The session's records in file order, exactly as `oneharness history show
    --format json` prints them."""
    unavailable: Unavailable | None
    """Why there are no `records`; `null` when there are."""


type LlmlintConversation = HistoryConversation
"""llmlint's own `history-conversation` document, as llmlint wrote it; `llmlint schema history-conversation` describes it."""


type LintUnavailable = Literal['no-lint-run', 'missing', 'older-llmlint', 'unreachable']
"""Why llmlint could not be asked about a case's lint run.
- `no-lint-run`: The case never ran llmlint.
- `missing`: The run is gone.
- `older-llmlint`: The llmlint here is older than the one that can answer; `needs` names it.
- `unreachable`: The discovery plugin that holds it did not answer."""


class TestLint(Document):
    """The lint run behind one case of one suite run, or a part of it."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    suite: SuiteId
    """The suite run's id."""
    case: Annotated[str, Field(pattern='\\S')]
    """The case's name."""
    what: LintPart
    """Which of `run`, `diff` and `conversation` is given."""
    run: LlmlintRun | None
    diff: LlmlintDiff | None
    conversation: LlmlintConversation | None
    unavailable: LintUnavailable | None
    """Why none is given; `null` when one is."""
    needs: ToolVersion | None
    """The llmlint version `older-llmlint` asks for."""


class RepositoryTestUsage(Document):
    """The disk one repository's suite runs take."""
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    suites: Annotated[int, Field(ge=0)]
    bytes: Annotated[int, Field(ge=0)]


class DiscoveredUsage(Document):
    """The disk what is indexed from one discovery plugin takes."""
    name: DiscoveryName
    """The discovery plugin's name."""
    bytes: Annotated[int, Field(ge=0)]


class TestUsage(Document):
    """The disk suite runs take: this machine's own, and apart from it what is
    indexed from each discovery plugin."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    directory: Directory
    """The history directory."""
    bytes: Annotated[int, Field(ge=0)]
    suites: Annotated[int, Field(ge=0)]
    lint_bytes: Annotated[int, Field(ge=0)]
    """The part of `bytes` that the suites' lint runs take."""
    oldest: Timestamp | None
    """When the oldest suite run was; `null` when there is none."""
    newest: Timestamp | None
    """When the newest suite run was; `null` when there is none."""
    repositories: list[RepositoryTestUsage]
    discovered: list[DiscoveredUsage]


class TestPrune(Document):
    """What a prune removes."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    suites: Annotated[int, Field(ge=0)]
    runs: Annotated[int, Field(ge=0)]
    """The suites' lint runs."""
    bytes: Annotated[int, Field(ge=0)]
    applied: bool
    """Whether it was removed, rather than only counted."""


class TestRefresh(Document):
    """Where each discovery plugin stands after being asked for what is new."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    discovery: list[Discovery]


type DiscoveryCursor = Annotated[str, Field(pattern='\\S')]
"""How far a discovery plugin has been read: its own word, given back as it
came."""


class TestDiscoveryRequestDiscover(Document):
    """Asks for the suite runs recorded since `cursor`."""
    request: Literal['discover']
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    cursor: DiscoveryCursor | None
    """The `cursor` the plugin last answered with; `null` the first time."""


class TestDiscoveryRequestRead(Document):
    """Asks for the lint run behind one case of a suite run it gave."""
    request: Literal['read']
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    suite: SuiteId
    """The suite run's id."""
    case: Annotated[str, Field(pattern='\\S')]
    """The case's name."""
    what: LintPart
    index: Annotated[int, Field(ge=0)] | None
    """Which of the lint run's `conversations`, from 0; `null` for a `run` or
    a `diff`."""


type TestDiscoveryRequest = TestDiscoveryRequestDiscover | TestDiscoveryRequestRead
"""What llmlint-test writes to a discovery plugin, as one JSON document on its
standard input."""


type DiscoveryErrorKind = Literal['config', 'auth', 'rate-limited', 'unavailable']
"""What kept a discovery plugin from answering.
- `config`: Its configuration is wrong.
- `auth`: It was refused access.
- `rate-limited`: It must wait before asking again.
- `unavailable`: What it reads from is unavailable."""


class DiscoveryError(Document):
    """A discovery plugin's failure to answer."""
    kind: DiscoveryErrorKind
    retry_after_seconds: Annotated[int, Field(ge=0)] | None
    """How long to leave it alone."""


class TestDiscoveryRefusal(Document):
    """The answer to any request a discovery plugin cannot serve."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    error: DiscoveryError


class TestRead(Document):
    """The answer to a `read`."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    lint: TestLint


class RuleEvaluation(Document):
    """One time a test judged a rule, with the rule."""
    rule: RuleRef
    suite: SuiteId
    """The suite run's id."""
    case: Annotated[str, Field(pattern='\\S')]
    """The case's name."""
    timestamp: Timestamp
    repository: RepositoryId | None
    """The repository, as `host/owner/name`."""
    commit: Annotated[str, Field(pattern='^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$')]
    url: Url | None
    """Where a person can read the commit."""
    files: list[FilePath]
    """The paths the commit changed."""
    outcome: Outcome
    rationale: str | None
    violations: list[Violation]
    definition_digest: Digest | None
    """Which wording was judged."""


class Wording(Document):
    """The text behind one `definition_digest`."""
    rule: RuleRef
    digest: Digest
    description: str


class TestDiscovered(Document):
    """What a discovery plugin found: its answer to `discover`."""
    schema_version: Annotated[Literal[1], BeforeValidator(no_boolean)]
    suites: list[TestSuite]
    """Suite runs recorded since the request's `cursor`."""
    evaluations: list[RuleEvaluation]
    """Every rule judged in those suite runs, one no case expects anything of
    included."""
    wordings: list[Wording]
    """The wording behind every `definition_digest` in `evaluations`: an answer
    naming one it does not carry here, for that rule, is refused."""
    cursor: DiscoveryCursor | None
    """What the next `discover` should carry to get only what is newer."""
    more: bool
    """Whether there is already more to ask for."""


type TestDiscoveryAnswer = TestDiscoveryRefusal | TestRead | TestDiscovered
"""What a discovery plugin writes back, as one JSON document on its standard
output. Which answer it is shows in its members: `error` is read first, then
`lint`."""
