/* Generated from the tool's schema bundle. Do not edit. */
export const SCHEMAS: object = {
 "$schema": "https://json-schema.org/draft/2020-12/schema",
 "title": "Documents",
 "description": "Every llmlint-test document, by name.",
 "type": "object",
 "properties": {
  "rule-examples": {
   "$ref": "#/$defs/RuleExamples"
  },
  "test-suites": {
   "$ref": "#/$defs/TestSuites"
  },
  "test-suite": {
   "$ref": "#/$defs/TestSuite"
  },
  "test-cases": {
   "$ref": "#/$defs/TestCases"
  },
  "test-case": {
   "$ref": "#/$defs/TestCase"
  },
  "test-evaluations": {
   "$ref": "#/$defs/TestEvaluations"
  },
  "test-lint": {
   "$ref": "#/$defs/TestLint"
  },
  "test-usage": {
   "$ref": "#/$defs/TestUsage"
  },
  "test-prune": {
   "$ref": "#/$defs/TestPrune"
  },
  "test-refresh": {
   "$ref": "#/$defs/TestRefresh"
  },
  "test-discovery-request": {
   "$ref": "#/$defs/TestDiscoveryRequest"
  },
  "test-discovery-answer": {
   "$ref": "#/$defs/TestDiscoveryAnswer"
  }
 },
 "required": [
  "rule-examples",
  "test-suites",
  "test-suite",
  "test-cases",
  "test-case",
  "test-evaluations",
  "test-lint",
  "test-usage",
  "test-prune",
  "test-refresh",
  "test-discovery-request",
  "test-discovery-answer"
 ],
 "$defs": {
  "RuleExamples": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "examples": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Example"
     }
    }
   },
   "required": [
    "schema_version",
    "examples"
   ],
   "description": "Passing and failing examples of rules, complete on its own."
  },
  "Example": {
   "type": "object",
   "properties": {
    "rule_id": {
     "anyOf": [
      {
       "$ref": "#/$defs/RuleId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The rule's id; `null` for a rule no config declares."
    },
    "rule": {
     "type": "string",
     "pattern": "^(?:[A-Za-z][A-Za-z0-9_]*)$",
     "description": "The rule's name."
    },
    "verdict": {
     "$ref": "#/$defs/Verdict",
     "description": "What the rule should say of the change."
    },
    "case": {
     "type": "string",
     "pattern": "\\S",
     "description": "The case's name."
    },
    "subject": {
     "type": [
      "string",
      "null"
     ],
     "description": "The commit's subject line."
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "commit": {
     "type": "string",
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "base": {
     "type": [
      "string",
      "null"
     ],
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$",
     "description": "The commit's parent; `null` for a root commit."
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 1,
     "description": "The pull request whose history holds the commit, where the case names one."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the commit."
    },
    "files": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/FilePath"
     },
     "description": "The paths the commit changed."
    },
    "patch": {
     "type": "string",
     "description": "The commit's own change, as a diff."
    },
    "at": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Place"
     },
     "description": "Where the case expects the rule to be violated, empty when it says\nnothing."
    },
    "rationales": {
     "type": "array",
     "items": {
      "type": "string",
      "pattern": "\\S"
     },
     "description": "What the case expects the rule's rationale to say, empty when it says\nnothing."
    }
   },
   "required": [
    "rule_id",
    "rule",
    "verdict",
    "case",
    "subject",
    "repository",
    "commit",
    "base",
    "pull_request",
    "url",
    "files",
    "patch",
    "at",
    "rationales"
   ],
   "description": "One case and what its expectations say of one rule, for showing the rule by."
  },
  "RuleId": {
   "description": "A rule's id: the id of the source that declares it, `#`, and its name.\nOne definition is one rule in every repository that uses it. Nothing\nstands before the `#` where the source was never recorded.",
   "type": "string",
   "pattern": "^[^\\r\\n]*#[A-Za-z][A-Za-z0-9_]*$"
  },
  "Verdict": {
   "oneOf": [
    {
     "type": "string",
     "const": "pass",
     "description": "The rule held."
    },
    {
     "type": "string",
     "const": "fail",
     "description": "The rule was violated."
    }
   ],
   "description": "A rule's verdict."
  },
  "RepositoryId": {
   "description": "A hosted repository, as `host/owner/name`. An owner may itself be nested\n(`host/group/team/name`).",
   "type": "string",
   "pattern": "^[^/\\s]+(?:/[^/\\s]+){2,}$"
  },
  "Url": {
   "description": "A web address a person can open.",
   "type": "string",
   "pattern": "^https?://\\S+$"
  },
  "FilePath": {
   "description": "A file's path as it was recorded: never blank, and otherwise unchecked,\nsince a file may have any name and a judge may misname one.",
   "type": "string",
   "pattern": "\\S"
  },
  "Place": {
   "type": "object",
   "properties": {
    "path": {
     "type": "string",
     "pattern": "^(?:(?:\\.(?:/\\.?)*/)?(?:[^/\\\\.]|[^/\\\\.][^/\\\\:][^/\\\\]*|\\.[^/\\\\.:][^/\\\\]*|\\.\\.[^/\\\\]+)(?:/(?:[^/\\\\.][^/\\\\]*|\\.(?:[^/\\\\.][^/\\\\]*|\\.[^/\\\\]+)?)?)*)$"
    },
    "start": {
     "$ref": "#/$defs/Position"
    },
    "end": {
     "$ref": "#/$defs/Position"
    },
    "side": {
     "$ref": "#/$defs/Side"
    },
    "text": {
     "type": "string",
     "description": "What stands there, read from the commit and never written by a person."
    }
   },
   "required": [
    "path",
    "start",
    "end",
    "side",
    "text"
   ],
   "description": "A place in a commit's change."
  },
  "Position": {
   "type": "object",
   "properties": {
    "line": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "Counted from 1."
    },
    "column": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "Counted from 1; `null` when the place is whole lines."
    }
   },
   "required": [
    "line",
    "column"
   ],
   "description": "One end of a place."
  },
  "Side": {
   "oneOf": [
    {
     "type": "string",
     "const": "after",
     "description": "The file as the change left it."
    },
    {
     "type": "string",
     "const": "before",
     "description": "The file before the change: removed lines."
    }
   ],
   "description": "Which side of a change a place is on."
  },
  "TestSuites": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "discovery": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Discovery"
     }
    },
    "rows": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/SuiteRow"
     }
    },
    "next_cursor": {
     "anyOf": [
      {
       "$ref": "#/$defs/PageCursor"
      },
      {
       "type": "null"
      }
     ],
     "description": "Asks for the next page; `null` on the last."
    },
    "total": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many rows every page holds together."
    }
   },
   "required": [
    "schema_version",
    "discovery",
    "rows",
    "next_cursor",
    "total"
   ],
   "description": "A page of suite runs, newest first."
  },
  "Discovery": {
   "type": "object",
   "properties": {
    "name": {
     "$ref": "#/$defs/DiscoveryName",
     "description": "The name it is registered under."
    },
    "state": {
     "$ref": "#/$defs/DiscoveryState"
    },
    "reason": {
     "anyOf": [
      {
       "$ref": "#/$defs/DiscoveryReason"
      },
      {
       "type": "null"
      }
     ],
     "description": "Why it is unavailable; `null` when `ok`."
    },
    "retry_after_seconds": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "How long it asked to be left alone."
    },
    "missing_env": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/VariableName"
     },
     "description": "The names of the variables its entry asks for that are not set."
    },
    "last_reached": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ],
     "description": "When it last answered; `null` if never."
    },
    "more": {
     "type": "boolean",
     "description": "Whether the last refresh stopped with more to fetch."
    }
   },
   "required": [
    "name",
    "state",
    "reason",
    "retry_after_seconds",
    "missing_env",
    "last_reached",
    "more"
   ],
   "description": "One registered discovery plugin: a program supplying history from somewhere\nother than this machine's files. It never holds the plugin's own error text\nor a variable's value."
  },
  "DiscoveryName": {
   "description": "The name a discovery plugin is registered under.",
   "type": "string",
   "pattern": "^[^\\r\\n]+$"
  },
  "DiscoveryState": {
   "type": "string",
   "enum": [
    "ok",
    "unavailable"
   ],
   "description": "Whether a discovery plugin answered."
  },
  "DiscoveryReason": {
   "oneOf": [
    {
     "type": "string",
     "const": "not-yet-reached",
     "description": "It has not been asked yet."
    },
    {
     "type": "string",
     "const": "not-started",
     "description": "Its program could not be started."
    },
    {
     "type": "string",
     "const": "crashed",
     "description": "It ended without answering."
    },
    {
     "type": "string",
     "const": "timed-out",
     "description": "It did not answer in time."
    },
    {
     "type": "string",
     "const": "invalid-answer",
     "description": "Its answer was not the document it was asked for."
    },
    {
     "type": "string",
     "const": "unsupported-version",
     "description": "It speaks a `schema_version` that is not read here."
    },
    {
     "type": "string",
     "const": "config",
     "description": "It answered that its configuration is wrong."
    },
    {
     "type": "string",
     "const": "auth",
     "description": "It answered that it was refused access."
    },
    {
     "type": "string",
     "const": "rate-limited",
     "description": "It answered that it must wait."
    },
    {
     "type": "string",
     "const": "unavailable",
     "description": "It answered that what it reads from is unavailable."
    }
   ],
   "description": "Why a discovery plugin is unavailable."
  },
  "VariableName": {
   "description": "An environment variable's name.",
   "type": "string",
   "pattern": "^[^=\\s\\x00]+$"
  },
  "Timestamp": {
   "description": "A moment, as RFC 3339 in UTC (`2026-07-04T15:30:00Z`).",
   "type": "string",
   "pattern": "^(?:[0-9]{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12][0-9]|3[01])|(?:0[469]|11)-(?:0[1-9]|[12][0-9]|30)|02-(?:0[1-9]|1[0-9]|2[0-8]))|(?:[0-9]{2}(?:0[48]|[2468][048]|[13579][26])|(?:[02468][048]|[13579][26])00)-02-29)T(?:[01][0-9]|2[0-3]):[0-5][0-9]:(?:[0-5][0-9]|60)(?:\\.[0-9]+)?Z$"
  },
  "SuiteRow": {
   "type": "object",
   "properties": {
    "id": {
     "$ref": "#/$defs/SuiteId"
    },
    "started": {
     "$ref": "#/$defs/Timestamp"
    },
    "finished": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ]
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "directory": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ],
     "description": "The directory it ran in."
    },
    "tool_version": {
     "$ref": "#/$defs/ToolVersion",
     "description": "llmlint-test's version."
    },
    "llmlint_version": {
     "anyOf": [
      {
       "$ref": "#/$defs/ToolVersion"
      },
      {
       "type": "null"
      }
     ]
    },
    "harness_labels": {
     "type": "object",
     "additionalProperties": false,
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     },
     "description": "The labels the harness's own history holds for it."
    },
    "case_count": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many cases it ran. A `test-suite` holds the cases themselves too, as\n`cases`."
    },
    "passed_count": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many of them answered as expected."
    },
    "discovered_by": {
     "$ref": "#/$defs/DiscoveredBy",
     "description": "The discovery plugin it came through, `local` being this machine's own\nhistory. llmlint-test writes the registered name over whatever a\n`test-discovery-answer` gives."
    }
   },
   "required": [
    "id",
    "started",
    "finished",
    "repository",
    "directory",
    "tool_version",
    "llmlint_version",
    "harness_labels",
    "case_count",
    "passed_count",
    "discovered_by"
   ],
   "description": "One execution of llmlint-test."
  },
  "SuiteId": {
   "description": "The id of one suite run.",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "Directory": {
   "description": "A directory's absolute path, on whichever platform recorded it.",
   "type": "string",
   "pattern": "^(?:/|[A-Za-z]:[/\\\\]|\\\\\\\\)"
  },
  "ToolVersion": {
   "description": "A released tool's version (`0.5.0`).",
   "type": "string",
   "pattern": "^[0-9]+\\.[0-9]+\\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?$"
  },
  "LabelValue": {
   "description": "A label's value: 1 to 256 characters, none of them a control character.",
   "type": "string",
   "pattern": "^[^\\x00-\\x1f\\x7f-\\x9f]{1,256}$"
  },
  "DiscoveredBy": {
   "description": "Where a row came from: `local`, this machine's own history, or the name of the discovery plugin it came through.",
   "anyOf": [
    {
     "type": "string",
     "const": "local"
    },
    {
     "$ref": "#/$defs/DiscoveryName"
    }
   ]
  },
  "PageCursor": {
   "description": "Where a page starts: given back as it came, and read by nothing else.",
   "type": "string",
   "pattern": "\\S"
  },
  "TestSuite": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "id": {
     "$ref": "#/$defs/SuiteId"
    },
    "started": {
     "$ref": "#/$defs/Timestamp"
    },
    "finished": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ]
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "directory": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ],
     "description": "The directory it ran in."
    },
    "tool_version": {
     "$ref": "#/$defs/ToolVersion",
     "description": "llmlint-test's version."
    },
    "llmlint_version": {
     "anyOf": [
      {
       "$ref": "#/$defs/ToolVersion"
      },
      {
       "type": "null"
      }
     ]
    },
    "harness_labels": {
     "type": "object",
     "additionalProperties": false,
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     },
     "description": "The labels the harness's own history holds for it."
    },
    "case_count": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many cases it ran. A `test-suite` holds the cases themselves too, as\n`cases`."
    },
    "passed_count": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many of them answered as expected."
    },
    "discovered_by": {
     "$ref": "#/$defs/DiscoveredBy",
     "description": "The discovery plugin it came through, `local` being this machine's own\nhistory. llmlint-test writes the registered name over whatever a\n`test-discovery-answer` gives."
    },
    "cases": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/CaseRun"
     },
     "description": "Every case it ran, in the order it ran them; `case_count` is how many."
    }
   },
   "required": [
    "schema_version",
    "id",
    "started",
    "finished",
    "repository",
    "directory",
    "tool_version",
    "llmlint_version",
    "harness_labels",
    "case_count",
    "passed_count",
    "discovered_by",
    "cases"
   ],
   "description": "One suite run, with every case it ran."
  },
  "CaseRun": {
   "type": "object",
   "properties": {
    "name": {
     "type": "string",
     "pattern": "\\S"
    },
    "subject": {
     "type": [
      "string",
      "null"
     ],
     "description": "The commit's subject line."
    },
    "commit": {
     "type": "string",
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "base": {
     "type": [
      "string",
      "null"
     ],
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$",
     "description": "The commit's parent; `null` for a root commit."
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 1,
     "description": "The pull request whose history holds the commit, where the case names one."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the commit."
    },
    "status": {
     "$ref": "#/$defs/CaseStatus",
     "description": "llmlint-test's own word for how it ended: shown, never interpreted."
    },
    "reason": {
     "type": [
      "string",
      "null"
     ],
     "description": "Why it ended without the result its status implies, as the report says\nit; `null` when there is nothing to say."
    },
    "passed": {
     "type": "boolean",
     "description": "Whether it answered as expected."
    },
    "seconds": {
     "type": "number",
     "format": "double"
    },
    "lint_run": {
     "anyOf": [
      {
       "$ref": "#/$defs/RunId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The id of its llmlint run; `null` where llmlint never ran."
    },
    "conversations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/CaseConversation"
     }
    },
    "expectations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Expectation"
     }
    }
   },
   "required": [
    "name",
    "subject",
    "commit",
    "base",
    "pull_request",
    "url",
    "status",
    "reason",
    "passed",
    "seconds",
    "lint_run",
    "conversations",
    "expectations"
   ],
   "description": "One case, as one suite run ran it."
  },
  "CaseStatus": {
   "description": "llmlint-test's own word for how a case ended (`passed`, `errored`): shown,\nnever interpreted. A later llmlint-test may use others, which is no change\nto this document's shape.",
   "type": "string",
   "pattern": "^[a-z]+(?:-[a-z]+)*$"
  },
  "RunId": {
   "description": "The id of one llmlint run.",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "CaseConversation": {
   "type": "object",
   "properties": {
    "index": {
     "type": "integer",
     "format": "uint32",
     "minimum": 0,
     "description": "Which of the lint run's `conversations`, from 0."
    },
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleId"
     },
     "description": "The rules judged in it."
    },
    "state": {
     "$ref": "#/$defs/ConversationState"
    }
   },
   "required": [
    "index",
    "rules",
    "state"
   ],
   "description": "One conversation of a case's lint run, briefly."
  },
  "ConversationState": {
   "type": "string",
   "enum": [
    "recorded",
    "not-recorded"
   ],
   "description": "Whether the harness kept a conversation."
  },
  "Expectation": {
   "type": "object",
   "properties": {
    "rule": {
     "$ref": "#/$defs/RuleRef"
    },
    "met": {
     "type": [
      "boolean",
      "null"
     ],
     "description": "Whether it held; `null` when the case ended before it was decided."
    },
    "actual": {
     "anyOf": [
      {
       "$ref": "#/$defs/Outcome"
      },
      {
       "type": "null"
      }
     ],
     "description": "The outcome llmlint gave the rule."
    },
    "rationale": {
     "type": [
      "string",
      "null"
     ],
     "description": "The rationale llmlint gave."
    },
    "violations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Violation"
     },
     "description": "The violations llmlint gave."
    },
    "reason": {
     "type": [
      "string",
      "null"
     ],
     "description": "Why it did or did not hold."
    },
    "cited": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Place"
     },
     "description": "Every place llmlint named, for `at` alone."
    }
   },
   "required": [
    "rule",
    "met",
    "actual",
    "rationale",
    "violations",
    "reason",
    "cited"
   ],
   "oneOf": [
    {
     "type": "object",
     "properties": {
      "kind": {
       "type": "string",
       "const": "result"
      },
      "expected": {
       "$ref": "#/$defs/Verdict"
      }
     },
     "required": [
      "kind",
      "expected"
     ],
     "description": "The verdict."
    },
    {
     "type": "object",
     "properties": {
      "kind": {
       "type": "string",
       "const": "relevant"
      },
      "expected": {
       "type": "boolean"
      }
     },
     "required": [
      "kind",
      "expected"
     ],
     "description": "Whether the rule applies at all."
    },
    {
     "type": "object",
     "properties": {
      "kind": {
       "type": "string",
       "const": "rationale"
      },
      "expected": {
       "type": "string",
       "pattern": "\\S"
      }
     },
     "required": [
      "kind",
      "expected"
     ],
     "description": "What its rationale says."
    },
    {
     "type": "object",
     "properties": {
      "kind": {
       "type": "string",
       "const": "at"
      },
      "expected": {
       "$ref": "#/$defs/Place"
      }
     },
     "required": [
      "kind",
      "expected"
     ],
     "description": "Where it is violated."
    }
   ],
   "description": "One expectation of a case, and what llmlint said."
  },
  "RuleRef": {
   "type": "object",
   "properties": {
    "id": {
     "anyOf": [
      {
       "$ref": "#/$defs/RuleId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The rule's id, which joins its tests to its history; `null` for a rule no\nconfig declares."
    },
    "name": {
     "type": "string",
     "pattern": "^(?:[A-Za-z][A-Za-z0-9_]*)$"
    },
    "source": {
     "anyOf": [
      {
       "$ref": "#/$defs/Source"
      },
      {
       "type": "null"
      }
     ],
     "description": "The file that declares it."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read it."
    }
   },
   "required": [
    "id",
    "name",
    "source",
    "url"
   ],
   "description": "A rule, as a test names it."
  },
  "Source": {
   "type": "object",
   "properties": {
    "id": {
     "$ref": "#/$defs/SourceId"
    },
    "kind": {
     "$ref": "#/$defs/SourceKind"
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The hosted repository, as `host/owner/name`."
    },
    "path": {
     "anyOf": [
      {
       "$ref": "#/$defs/FilePath"
      },
      {
       "type": "null"
      }
     ],
     "description": "The file's path: in its repository, else on its machine."
    },
    "ref": {
     "anyOf": [
      {
       "$ref": "#/$defs/Revision"
      },
      {
       "type": "null"
      }
     ],
     "description": "The commit, branch or tag the file was read at."
    },
    "version": {
     "anyOf": [
      {
       "$ref": "#/$defs/DeclaredVersion"
      },
      {
       "type": "null"
      }
     ],
     "description": "The version the file declares."
    },
    "pin": {
     "anyOf": [
      {
       "$ref": "#/$defs/VersionPin"
      },
      {
       "type": "null"
      }
     ],
     "description": "The version the config asked for (the `1` of `…@1`)."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the file."
    }
   },
   "required": [
    "id",
    "kind",
    "repository",
    "path",
    "ref",
    "version",
    "pin",
    "url"
   ],
   "description": "The file that declares a rule."
  },
  "SourceId": {
   "description": "The id of a file that declares rules: `host/owner/name/path` where the file\nlives in a hosted repository, whether it was read from a checkout or from a\nplugin address naming that repository; else the plugin address without its\npin; else `local:` and the absolute path. A file on the machine a discovery\nplugin reads has the name that plugin is registered under in place of `local`.",
   "type": "string",
   "pattern": "^(?:[^/:\\s]+(?::[0-9]+)?(?:/[^/\\r\\n]+){3,}|(?:https?|file)://[^\\r\\n]+|[a-z0-9-]+:(?:/|[A-Za-z]:[/\\\\]|\\\\\\\\)[^\\r\\n]*)$"
  },
  "SourceKind": {
   "oneOf": [
    {
     "type": "string",
     "const": "plugin",
     "description": "A shared rule set a config names under `plugins`."
    },
    {
     "type": "string",
     "const": "file",
     "description": "A config file."
    }
   ],
   "description": "What kind of file declares a rule."
  },
  "Revision": {
   "description": "What a file was read at: a commit, a branch or a tag.",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "DeclaredVersion": {
   "description": "The version a rule set declares: 1 to 3 numbers (`2`, `2.1`, `2.1.0`).",
   "type": "string",
   "pattern": "^[0-9]+(?:\\.[0-9]+){0,2}$"
  },
  "VersionPin": {
   "description": "The version of a rule set a config asks for: the leading numbers of the ones\nit takes (the `1` of `…@1`).",
   "type": "string",
   "pattern": "^[0-9]+(?:\\.[0-9]+){0,2}$"
  },
  "Outcome": {
   "oneOf": [
    {
     "type": "string",
     "const": "pass",
     "description": "Judged, and it held."
    },
    {
     "type": "string",
     "const": "fail",
     "description": "Judged, and it was violated."
    },
    {
     "type": "string",
     "const": "not_relevant",
     "description": "It does not apply to the change."
    },
    {
     "type": "string",
     "const": "skipped",
     "description": "No file it covers was in the run."
    },
    {
     "type": "string",
     "const": "ignored",
     "description": "Every file it covers is suppressed by an ignore directive."
    },
    {
     "type": "string",
     "const": "errored",
     "description": "No usable verdict came back."
    }
   ],
   "description": "How a rule came out of a run."
  },
  "Violation": {
   "type": "object",
   "properties": {
    "file": {
     "anyOf": [
      {
       "$ref": "#/$defs/FilePath"
      },
      {
       "type": "null"
      }
     ],
     "description": "The file, relative to the run's directory."
    },
    "line": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "The first line, counted from 1."
    },
    "end_line": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "The last line, where the violation spans several."
    },
    "message": {
     "type": [
      "string",
      "null"
     ],
     "description": "What is wrong there."
    }
   },
   "required": [
    "file",
    "line",
    "end_line",
    "message"
   ],
   "description": "One place a rule was violated, as the judge reported it."
  },
  "TestCases": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "discovery": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Discovery"
     }
    },
    "rows": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/CaseRow"
     }
    },
    "next_cursor": {
     "anyOf": [
      {
       "$ref": "#/$defs/PageCursor"
      },
      {
       "type": "null"
      }
     ],
     "description": "Asks for the next page; `null` on the last."
    },
    "total": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many rows every page holds together."
    }
   },
   "required": [
    "schema_version",
    "discovery",
    "rows",
    "next_cursor",
    "total"
   ],
   "description": "A page of cases, with how each has fared."
  },
  "CaseRow": {
   "type": "object",
   "properties": {
    "name": {
     "type": "string",
     "pattern": "\\S"
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "subject": {
     "type": [
      "string",
      "null"
     ],
     "description": "The commit's subject line."
    },
    "commit": {
     "type": "string",
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "base": {
     "type": [
      "string",
      "null"
     ],
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$",
     "description": "The commit's parent; `null` for a root commit."
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 1,
     "description": "The pull request whose history holds the commit, where the case names one."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the commit."
    },
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleRef"
     },
     "description": "The rules it expects something of."
    },
    "status": {
     "$ref": "#/$defs/CaseStatus",
     "description": "How its latest run ended, in llmlint-test's own word: shown, never\ninterpreted."
    },
    "passed": {
     "type": "boolean",
     "description": "Whether its latest run answered as expected."
    },
    "last_run": {
     "$ref": "#/$defs/Timestamp",
     "description": "When its latest run was."
    },
    "recent": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RecentCase"
     },
     "description": "Its newest 20 runs, oldest first."
    }
   },
   "required": [
    "name",
    "repository",
    "subject",
    "commit",
    "base",
    "pull_request",
    "url",
    "rules",
    "status",
    "passed",
    "last_run",
    "recent"
   ],
   "description": "One case and how it has fared."
  },
  "RecentCase": {
   "type": "object",
   "properties": {
    "suite": {
     "$ref": "#/$defs/SuiteId",
     "description": "The suite run's id."
    },
    "timestamp": {
     "$ref": "#/$defs/Timestamp"
    },
    "status": {
     "$ref": "#/$defs/CaseStatus",
     "description": "llmlint-test's own word for how it ended: shown, never interpreted."
    },
    "passed": {
     "type": "boolean"
    }
   },
   "required": [
    "suite",
    "timestamp",
    "status",
    "passed"
   ],
   "description": "One run of a case, briefly."
  },
  "TestCase": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "discovery": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Discovery"
     }
    },
    "name": {
     "type": "string",
     "pattern": "\\S"
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "subject": {
     "type": [
      "string",
      "null"
     ],
     "description": "The commit's subject line."
    },
    "commit": {
     "type": "string",
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "base": {
     "type": [
      "string",
      "null"
     ],
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$",
     "description": "The commit's parent; `null` for a root commit."
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 1,
     "description": "The pull request whose history holds the commit, where the case names one."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the commit."
    },
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleRef"
     },
     "description": "The rules it expects something of."
    },
    "status": {
     "$ref": "#/$defs/CaseStatus",
     "description": "How its latest run ended, in llmlint-test's own word: shown, never\ninterpreted."
    },
    "passed": {
     "type": "boolean",
     "description": "Whether its latest run answered as expected."
    },
    "last_run": {
     "$ref": "#/$defs/Timestamp",
     "description": "When its latest run was."
    },
    "recent": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RecentCase"
     },
     "description": "Its newest 20 runs, oldest first."
    },
    "runs": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/CaseRunInSuite"
     }
    },
    "next_cursor": {
     "anyOf": [
      {
       "$ref": "#/$defs/PageCursor"
      },
      {
       "type": "null"
      }
     ],
     "description": "Asks for the next page of `runs`; `null` on the last."
    },
    "total": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many `runs` every page holds together."
    }
   },
   "required": [
    "schema_version",
    "discovery",
    "name",
    "repository",
    "subject",
    "commit",
    "base",
    "pull_request",
    "url",
    "rules",
    "status",
    "passed",
    "last_run",
    "recent",
    "runs",
    "next_cursor",
    "total"
   ],
   "description": "One case and a page of its runs, newest first."
  },
  "CaseRunInSuite": {
   "type": "object",
   "properties": {
    "suite": {
     "$ref": "#/$defs/SuiteId",
     "description": "The suite run's id."
    },
    "timestamp": {
     "$ref": "#/$defs/Timestamp"
    },
    "name": {
     "type": "string",
     "pattern": "\\S"
    },
    "subject": {
     "type": [
      "string",
      "null"
     ],
     "description": "The commit's subject line."
    },
    "commit": {
     "type": "string",
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "base": {
     "type": [
      "string",
      "null"
     ],
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$",
     "description": "The commit's parent; `null` for a root commit."
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 1,
     "description": "The pull request whose history holds the commit, where the case names one."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the commit."
    },
    "status": {
     "$ref": "#/$defs/CaseStatus",
     "description": "llmlint-test's own word for how it ended: shown, never interpreted."
    },
    "reason": {
     "type": [
      "string",
      "null"
     ],
     "description": "Why it ended without the result its status implies, as the report says\nit; `null` when there is nothing to say."
    },
    "passed": {
     "type": "boolean",
     "description": "Whether it answered as expected."
    },
    "seconds": {
     "type": "number",
     "format": "double"
    },
    "lint_run": {
     "anyOf": [
      {
       "$ref": "#/$defs/RunId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The id of its llmlint run; `null` where llmlint never ran."
    },
    "conversations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/CaseConversation"
     }
    },
    "expectations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Expectation"
     }
    }
   },
   "required": [
    "suite",
    "timestamp",
    "name",
    "subject",
    "commit",
    "base",
    "pull_request",
    "url",
    "status",
    "reason",
    "passed",
    "seconds",
    "lint_run",
    "conversations",
    "expectations"
   ],
   "description": "One run of one case, with the suite run it was part of."
  },
  "TestEvaluations": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "discovery": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Discovery"
     }
    },
    "rule": {
     "$ref": "#/$defs/RuleRef"
    },
    "versions": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleVersion"
     },
     "description": "Its wordings, newest first."
    },
    "counts": {
     "$ref": "#/$defs/Counts"
    },
    "evaluations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/TestEvaluation"
     }
    },
    "next_cursor": {
     "anyOf": [
      {
       "$ref": "#/$defs/PageCursor"
      },
      {
       "type": "null"
      }
     ],
     "description": "Asks for the next page of `evaluations`; `null` on the last."
    },
    "total": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many `evaluations` every page holds together."
    }
   },
   "required": [
    "schema_version",
    "discovery",
    "rule",
    "versions",
    "counts",
    "evaluations",
    "next_cursor",
    "total"
   ],
   "description": "Every time a test judged one rule: a page of them, newest first."
  },
  "RuleVersion": {
   "type": "object",
   "properties": {
    "digest": {
     "$ref": "#/$defs/Digest"
    },
    "description": {
     "type": "string"
    },
    "first_seen": {
     "$ref": "#/$defs/Timestamp"
    },
    "last_seen": {
     "$ref": "#/$defs/Timestamp"
    }
   },
   "required": [
    "digest",
    "description",
    "first_seen",
    "last_seen"
   ],
   "description": "One wording a rule has had."
  },
  "Digest": {
   "description": "The SHA-256, in lowercase hexadecimal, of what a judge is told of a rule:\ntwo evaluations with one digest judged the same wording.",
   "type": "string",
   "pattern": "^[0-9a-f]{64}$"
  },
  "Counts": {
   "type": "object",
   "properties": {
    "pass": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "fail": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "not_relevant": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "skipped": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "ignored": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "errored": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    }
   },
   "required": [
    "pass",
    "fail",
    "not_relevant",
    "skipped",
    "ignored",
    "errored"
   ],
   "description": "How many times each outcome occurred."
  },
  "TestEvaluation": {
   "type": "object",
   "properties": {
    "suite": {
     "$ref": "#/$defs/SuiteId",
     "description": "The suite run's id."
    },
    "case": {
     "type": "string",
     "pattern": "\\S",
     "description": "The case's name."
    },
    "timestamp": {
     "$ref": "#/$defs/Timestamp"
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "commit": {
     "type": "string",
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the commit."
    },
    "files": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/FilePath"
     },
     "description": "The paths the commit changed."
    },
    "outcome": {
     "$ref": "#/$defs/Outcome"
    },
    "rationale": {
     "type": [
      "string",
      "null"
     ]
    },
    "violations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Violation"
     }
    },
    "definition_digest": {
     "anyOf": [
      {
       "$ref": "#/$defs/Digest"
      },
      {
       "type": "null"
      }
     ],
     "description": "Which wording was judged."
    }
   },
   "required": [
    "suite",
    "case",
    "timestamp",
    "repository",
    "commit",
    "url",
    "files",
    "outcome",
    "rationale",
    "violations",
    "definition_digest"
   ],
   "description": "One time a test judged a rule."
  },
  "TestLint": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "suite": {
     "$ref": "#/$defs/SuiteId",
     "description": "The suite run's id."
    },
    "case": {
     "type": "string",
     "pattern": "\\S",
     "description": "The case's name."
    },
    "what": {
     "$ref": "#/$defs/LintPart",
     "description": "Which of `run`, `diff` and `conversation` is given."
    },
    "run": {
     "anyOf": [
      {
       "$ref": "#/$defs/LlmlintRun"
      },
      {
       "type": "null"
      }
     ]
    },
    "diff": {
     "anyOf": [
      {
       "$ref": "#/$defs/LlmlintDiff"
      },
      {
       "type": "null"
      }
     ]
    },
    "conversation": {
     "anyOf": [
      {
       "$ref": "#/$defs/LlmlintConversation"
      },
      {
       "type": "null"
      }
     ]
    },
    "unavailable": {
     "anyOf": [
      {
       "$ref": "#/$defs/LintUnavailable"
      },
      {
       "type": "null"
      }
     ],
     "description": "Why none is given; `null` when one is."
    },
    "needs": {
     "anyOf": [
      {
       "$ref": "#/$defs/ToolVersion"
      },
      {
       "type": "null"
      }
     ],
     "description": "The llmlint version `older-llmlint` asks for."
    }
   },
   "required": [
    "schema_version",
    "suite",
    "case",
    "what",
    "run",
    "diff",
    "conversation",
    "unavailable",
    "needs"
   ],
   "description": "The lint run behind one case of one suite run, or a part of it."
  },
  "LintPart": {
   "oneOf": [
    {
     "type": "string",
     "const": "run",
     "description": "The run itself."
    },
    {
     "type": "string",
     "const": "diff",
     "description": "Its diff."
    },
    {
     "type": "string",
     "const": "conversation",
     "description": "One of its conversations."
    }
   ],
   "description": "What part of a case's lint run to read."
  },
  "LlmlintRun": {
   "description": "llmlint's own `history-run` document, as llmlint wrote it; `llmlint schema history-run` describes it.",
   "$ref": "#/$defs/HistoryRun"
  },
  "LlmlintDiff": {
   "description": "llmlint's own `history-diff` document, as llmlint wrote it; `llmlint schema history-diff` describes it.",
   "$ref": "#/$defs/HistoryDiff"
  },
  "LlmlintConversation": {
   "description": "llmlint's own `history-conversation` document, as llmlint wrote it; `llmlint schema history-conversation` describes it.",
   "$ref": "#/$defs/HistoryConversation"
  },
  "LintUnavailable": {
   "oneOf": [
    {
     "type": "string",
     "const": "no-lint-run",
     "description": "The case never ran llmlint."
    },
    {
     "type": "string",
     "const": "missing",
     "description": "The run is gone."
    },
    {
     "type": "string",
     "const": "older-llmlint",
     "description": "The llmlint here is older than the one that can answer; `needs` names it."
    },
    {
     "type": "string",
     "const": "unreachable",
     "description": "The discovery plugin that holds it did not answer."
    }
   ],
   "description": "Why llmlint could not be asked about a case's lint run."
  },
  "TestUsage": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "directory": {
     "$ref": "#/$defs/Directory",
     "description": "The history directory."
    },
    "bytes": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "suites": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "lint_bytes": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "The part of `bytes` that the suites' lint runs take."
    },
    "oldest": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ],
     "description": "When the oldest suite run was; `null` when there is none."
    },
    "newest": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ],
     "description": "When the newest suite run was; `null` when there is none."
    },
    "repositories": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RepositoryTestUsage"
     }
    },
    "discovered": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/DiscoveredUsage"
     }
    }
   },
   "required": [
    "schema_version",
    "directory",
    "bytes",
    "suites",
    "lint_bytes",
    "oldest",
    "newest",
    "repositories",
    "discovered"
   ],
   "description": "The disk suite runs take: this machine's own, and apart from it what is\nindexed from each discovery plugin."
  },
  "RepositoryTestUsage": {
   "type": "object",
   "properties": {
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "suites": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "bytes": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    }
   },
   "required": [
    "repository",
    "suites",
    "bytes"
   ],
   "description": "The disk one repository's suite runs take."
  },
  "DiscoveredUsage": {
   "type": "object",
   "properties": {
    "name": {
     "$ref": "#/$defs/DiscoveryName",
     "description": "The discovery plugin's name."
    },
    "bytes": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    }
   },
   "required": [
    "name",
    "bytes"
   ],
   "description": "The disk what is indexed from one discovery plugin takes."
  },
  "TestPrune": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "suites": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "runs": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "The suites' lint runs."
    },
    "bytes": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "applied": {
     "type": "boolean",
     "description": "Whether it was removed, rather than only counted."
    }
   },
   "required": [
    "schema_version",
    "suites",
    "runs",
    "bytes",
    "applied"
   ],
   "description": "What a prune removes."
  },
  "TestRefresh": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "discovery": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Discovery"
     }
    }
   },
   "required": [
    "schema_version",
    "discovery"
   ],
   "description": "Where each discovery plugin stands after being asked for what is new."
  },
  "TestDiscoveryRequest": {
   "oneOf": [
    {
     "type": "object",
     "properties": {
      "request": {
       "type": "string",
       "const": "discover"
      },
      "schema_version": {
       "type": "integer",
       "const": 1
      },
      "cursor": {
       "anyOf": [
        {
         "$ref": "#/$defs/DiscoveryCursor"
        },
        {
         "type": "null"
        }
       ],
       "description": "The `cursor` the plugin last answered with; `null` the first time."
      }
     },
     "required": [
      "request",
      "schema_version",
      "cursor"
     ],
     "description": "Asks for the suite runs recorded since `cursor`."
    },
    {
     "type": "object",
     "properties": {
      "request": {
       "type": "string",
       "const": "read"
      },
      "schema_version": {
       "type": "integer",
       "const": 1
      },
      "suite": {
       "$ref": "#/$defs/SuiteId",
       "description": "The suite run's id."
      },
      "case": {
       "type": "string",
       "pattern": "\\S",
       "description": "The case's name."
      },
      "what": {
       "$ref": "#/$defs/LintPart"
      },
      "index": {
       "type": [
        "integer",
        "null"
       ],
       "format": "uint32",
       "minimum": 0,
       "description": "Which of the lint run's `conversations`, from 0; `null` for a `run` or\na `diff`."
      }
     },
     "required": [
      "request",
      "schema_version",
      "suite",
      "case",
      "what",
      "index"
     ],
     "description": "Asks for the lint run behind one case of a suite run it gave."
    }
   ],
   "description": "What llmlint-test writes to a discovery plugin, as one JSON document on its\nstandard input."
  },
  "DiscoveryCursor": {
   "description": "How far a discovery plugin has been read: its own word, given back as it\ncame.",
   "type": "string",
   "pattern": "\\S"
  },
  "TestDiscoveryAnswer": {
   "anyOf": [
    {
     "$ref": "#/$defs/TestDiscoveryRefusal"
    },
    {
     "$ref": "#/$defs/TestRead"
    },
    {
     "$ref": "#/$defs/TestDiscovered"
    }
   ],
   "description": "What a discovery plugin writes back, as one JSON document on its standard\noutput. Which answer it is shows in its members: `error` is read first, then\n`lint`."
  },
  "TestDiscoveryRefusal": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "error": {
     "$ref": "#/$defs/DiscoveryError"
    }
   },
   "required": [
    "schema_version",
    "error"
   ],
   "description": "The answer to any request a discovery plugin cannot serve."
  },
  "DiscoveryError": {
   "type": "object",
   "properties": {
    "kind": {
     "$ref": "#/$defs/DiscoveryErrorKind"
    },
    "retry_after_seconds": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "How long to leave it alone."
    }
   },
   "required": [
    "kind",
    "retry_after_seconds"
   ],
   "description": "A discovery plugin's failure to answer."
  },
  "DiscoveryErrorKind": {
   "oneOf": [
    {
     "type": "string",
     "const": "config",
     "description": "Its configuration is wrong."
    },
    {
     "type": "string",
     "const": "auth",
     "description": "It was refused access."
    },
    {
     "type": "string",
     "const": "rate-limited",
     "description": "It must wait before asking again."
    },
    {
     "type": "string",
     "const": "unavailable",
     "description": "What it reads from is unavailable."
    }
   ],
   "description": "What kept a discovery plugin from answering."
  },
  "TestRead": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "lint": {
     "$ref": "#/$defs/TestLint"
    }
   },
   "required": [
    "schema_version",
    "lint"
   ],
   "description": "The answer to a `read`."
  },
  "TestDiscovered": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "suites": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/TestSuite"
     },
     "description": "Suite runs recorded since the request's `cursor`."
    },
    "evaluations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleEvaluation"
     },
     "description": "Every rule judged in those suite runs, one no case expects anything of\nincluded."
    },
    "wordings": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Wording"
     },
     "description": "The wording behind every `definition_digest` in `evaluations`: an answer\nnaming one it does not carry here, for that rule, is refused."
    },
    "cursor": {
     "anyOf": [
      {
       "$ref": "#/$defs/DiscoveryCursor"
      },
      {
       "type": "null"
      }
     ],
     "description": "What the next `discover` should carry to get only what is newer."
    },
    "more": {
     "type": "boolean",
     "description": "Whether there is already more to ask for."
    }
   },
   "required": [
    "schema_version",
    "suites",
    "evaluations",
    "wordings",
    "cursor",
    "more"
   ],
   "description": "What a discovery plugin found: its answer to `discover`."
  },
  "RuleEvaluation": {
   "type": "object",
   "properties": {
    "rule": {
     "$ref": "#/$defs/RuleRef"
    },
    "suite": {
     "$ref": "#/$defs/SuiteId",
     "description": "The suite run's id."
    },
    "case": {
     "type": "string",
     "pattern": "\\S",
     "description": "The case's name."
    },
    "timestamp": {
     "$ref": "#/$defs/Timestamp"
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "commit": {
     "type": "string",
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the commit."
    },
    "files": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/FilePath"
     },
     "description": "The paths the commit changed."
    },
    "outcome": {
     "$ref": "#/$defs/Outcome"
    },
    "rationale": {
     "type": [
      "string",
      "null"
     ]
    },
    "violations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Violation"
     }
    },
    "definition_digest": {
     "anyOf": [
      {
       "$ref": "#/$defs/Digest"
      },
      {
       "type": "null"
      }
     ],
     "description": "Which wording was judged."
    }
   },
   "required": [
    "rule",
    "suite",
    "case",
    "timestamp",
    "repository",
    "commit",
    "url",
    "files",
    "outcome",
    "rationale",
    "violations",
    "definition_digest"
   ],
   "description": "One time a test judged a rule, with the rule."
  },
  "Wording": {
   "type": "object",
   "properties": {
    "rule": {
     "$ref": "#/$defs/RuleRef"
    },
    "digest": {
     "$ref": "#/$defs/Digest"
    },
    "description": {
     "type": "string"
    }
   },
   "required": [
    "rule",
    "digest",
    "description"
   ],
   "description": "The text behind one `definition_digest`."
  },
  "HistoryConversation": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "run": {
     "$ref": "#/$defs/RunId",
     "description": "The run's id."
    },
    "index": {
     "type": "integer",
     "format": "uint32",
     "minimum": 0,
     "description": "Which of the run's `conversations`, from 0."
    },
    "conversation": {
     "$ref": "#/$defs/Conversation"
    },
    "records": {
     "type": [
      "array",
      "null"
     ],
     "items": true,
     "description": "The session's records in file order, exactly as `oneharness history show\n--format json` prints them."
    },
    "unavailable": {
     "anyOf": [
      {
       "$ref": "#/$defs/Unavailable"
      },
      {
       "type": "null"
      }
     ],
     "description": "Why there are no `records`; `null` when there are."
    }
   },
   "required": [
    "schema_version",
    "run",
    "index",
    "conversation",
    "records",
    "unavailable"
   ],
   "description": "One conversation of one run, with its transcript."
  },
  "Unavailable": {
   "oneOf": [
    {
     "type": "string",
     "const": "not-recorded",
     "description": "It was never recorded."
    },
    {
     "type": "string",
     "const": "missing",
     "description": "It was recorded, and is gone."
    },
    {
     "type": "string",
     "const": "unreadable",
     "description": "It is there, and cannot be read."
    },
    {
     "type": "string",
     "const": "unreachable",
     "description": "The discovery plugin that holds it did not answer."
    }
   ],
   "description": "Why something a run points to cannot be given."
  },
  "Conversation": {
   "type": "object",
   "properties": {
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleId"
     },
     "description": "The rules judged in it."
    },
    "harness": {
     "anyOf": [
      {
       "$ref": "#/$defs/HarnessName"
      },
      {
       "type": "null"
      }
     ]
    },
    "model": {
     "anyOf": [
      {
       "$ref": "#/$defs/ModelName"
      },
      {
       "type": "null"
      }
     ]
    },
    "session": {
     "anyOf": [
      {
       "$ref": "#/$defs/SessionId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The harness's session id."
    },
    "project": {
     "anyOf": [
      {
       "$ref": "#/$defs/ProjectId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The project the harness's history files it under."
    },
    "history_dir": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ],
     "description": "The directory of that history."
    },
    "history_ids": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/HistoryRecordId"
     },
     "description": "The records that history holds for it."
    },
    "state": {
     "$ref": "#/$defs/ConversationState"
    }
   },
   "required": [
    "rules",
    "harness",
    "model",
    "session",
    "project",
    "history_dir",
    "history_ids",
    "state"
   ],
   "description": "One session a judge held with a model."
  },
  "HistoryRecordId": {
   "description": "The id of one record in the harness's history.",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "ProjectId": {
   "description": "The project the harness's history files a session under.",
   "type": "string",
   "pattern": "\\S"
  },
  "SessionId": {
   "description": "The harness's own id of a session.",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "ModelName": {
   "description": "A model's name, as its harness spells it.",
   "type": "string",
   "pattern": "\\S"
  },
  "HarnessName": {
   "description": "A harness's name, as oneharness spells it (`claude-code`).",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "HistoryDiff": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "run": {
     "$ref": "#/$defs/RunId",
     "description": "The run's id."
    },
    "diff": {
     "anyOf": [
      {
       "$ref": "#/$defs/DiffFacts"
      },
      {
       "type": "null"
      }
     ],
     "description": "The change; `null` when the run judged no diff."
    },
    "patch": {
     "type": [
      "string",
      "null"
     ],
     "description": "The diff's text."
    },
    "unavailable": {
     "anyOf": [
      {
       "$ref": "#/$defs/Unavailable"
      },
      {
       "type": "null"
      }
     ],
     "description": "Why there is no `patch`: `not-recorded` when there was a diff and its text\nwas not kept. `null` when there is a `patch`, and when the run judged no\ndiff at all, since then nothing is missing."
    }
   },
   "required": [
    "schema_version",
    "run",
    "diff",
    "patch",
    "unavailable"
   ],
   "description": "The change one run judged, with its text."
  },
  "DiffFacts": {
   "type": "object",
   "properties": {
    "base": {
     "anyOf": [
      {
       "$ref": "#/$defs/CommitId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The commit the change is taken from."
    },
    "head": {
     "anyOf": [
      {
       "$ref": "#/$defs/CommitId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The commit judged; `null` when the working tree was."
    },
    "base_url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ]
    },
    "head_url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ]
    },
    "compare_url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read the change."
    },
    "files": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/DiffFile"
     }
    },
    "patch": {
     "type": "boolean",
     "description": "Whether the diff's text is kept (`history-diff` gives it)."
    }
   },
   "required": [
    "base",
    "head",
    "base_url",
    "head_url",
    "compare_url",
    "files",
    "patch"
   ],
   "description": "The change a run judged."
  },
  "DiffFile": {
   "type": "object",
   "properties": {
    "path": {
     "$ref": "#/$defs/FilePath"
    },
    "added": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "Lines added; `null` where lines are not counted (a binary file)."
    },
    "removed": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "Lines removed; `null` where lines are not counted (a binary file)."
    }
   },
   "required": [
    "path",
    "added",
    "removed"
   ],
   "description": "One file of a judged diff."
  },
  "CommitId": {
   "description": "A commit's full id, as git writes it: 40 (SHA-1) or 64 (SHA-256)\nlowercase hexadecimal digits.",
   "type": "string",
   "pattern": "^(?:[0-9a-f]{40}|[0-9a-f]{64})$"
  },
  "HistoryRun": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "id": {
     "$ref": "#/$defs/RunId"
    },
    "timestamp": {
     "$ref": "#/$defs/Timestamp"
    },
    "command": {
     "$ref": "#/$defs/CommandName"
    },
    "llmlint_version": {
     "anyOf": [
      {
       "$ref": "#/$defs/ToolVersion"
      },
      {
       "type": "null"
      }
     ]
    },
    "exit_code": {
     "type": [
      "integer",
      "null"
     ],
     "format": "int32"
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "directory": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ],
     "description": "The directory it ran in."
    },
    "counts": {
     "$ref": "#/$defs/Counts"
    },
    "diff": {
     "anyOf": [
      {
       "$ref": "#/$defs/DiffFacts"
      },
      {
       "type": "null"
      }
     ],
     "description": "The change it judged; `null` when it judged whole files, or when that was\nnever recorded (`recorded` tells the two apart)."
    },
    "labels": {
     "type": "object",
     "additionalProperties": false,
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     },
     "description": "The labels the caller gave the run."
    },
    "harness_labels": {
     "type": "object",
     "additionalProperties": false,
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     },
     "description": "The labels the harness's own history holds for it."
    },
    "recorded": {
     "$ref": "#/$defs/Recorded"
    },
    "discovered_by": {
     "$ref": "#/$defs/DiscoveredBy",
     "description": "The discovery plugin it came through, `local` being this machine's own\nhistory. llmlint writes the registered name over whatever a\n`discovery-answer` gives."
    },
    "rule_set": {
     "anyOf": [
      {
       "$ref": "#/$defs/RuleSet"
      },
      {
       "type": "null"
      }
     ],
     "description": "The rules it ran with."
    },
    "outcomes": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleOutcome"
     }
    },
    "errors": {
     "type": "array",
     "items": {
      "type": "string"
     },
     "description": "What kept judges from answering."
    },
    "conversations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Conversation"
     }
    }
   },
   "required": [
    "schema_version",
    "id",
    "timestamp",
    "command",
    "llmlint_version",
    "exit_code",
    "repository",
    "directory",
    "counts",
    "diff",
    "labels",
    "harness_labels",
    "recorded",
    "discovered_by",
    "rule_set",
    "outcomes",
    "errors",
    "conversations"
   ],
   "description": "One run, with everything recorded about it."
  },
  "RuleOutcome": {
   "type": "object",
   "properties": {
    "rule_id": {
     "$ref": "#/$defs/RuleId"
    },
    "outcome": {
     "$ref": "#/$defs/Outcome"
    },
    "rationale": {
     "type": [
      "string",
      "null"
     ]
    },
    "votes": {
     "anyOf": [
      {
       "$ref": "#/$defs/Votes"
      },
      {
       "type": "null"
      }
     ],
     "description": "`null` when no judge was asked."
    },
    "judges": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Judge"
     },
     "description": "Each judge's answer, empty where only the vote was kept."
    },
    "violations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Violation"
     }
    },
    "skip_reason": {
     "anyOf": [
      {
       "$ref": "#/$defs/SkipReason"
      },
      {
       "type": "null"
      }
     ],
     "description": "Why no judge was asked."
    },
    "conversations": {
     "type": "array",
     "items": {
      "type": "integer",
      "format": "uint32",
      "minimum": 0
     },
     "description": "Where it was judged: indexes, from 0, into the run's `conversations`."
    }
   },
   "required": [
    "rule_id",
    "outcome",
    "rationale",
    "votes",
    "judges",
    "violations",
    "skip_reason",
    "conversations"
   ],
   "description": "How one rule came out of one run."
  },
  "SkipReason": {
   "oneOf": [
    {
     "type": "string",
     "const": "no-files",
     "description": "No file it covers was in the run."
    },
    {
     "type": "string",
     "const": "all-files-ignored",
     "description": "Every file it covers is suppressed by an ignore directive."
    },
    {
     "type": "string",
     "const": "never-relevant",
     "description": "Its config says it is never relevant."
    }
   ],
   "description": "Why no judge was asked about a rule."
  },
  "Judge": {
   "type": "object",
   "properties": {
    "outcome": {
     "$ref": "#/$defs/JudgeOutcome"
    },
    "rationale": {
     "type": [
      "string",
      "null"
     ]
    },
    "violations": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Violation"
     },
     "description": "What this judge reported, empty where only the rule's own were kept."
    }
   },
   "required": [
    "outcome",
    "rationale",
    "violations"
   ],
   "description": "One judge's answer."
  },
  "JudgeOutcome": {
   "oneOf": [
    {
     "type": "string",
     "const": "pass",
     "description": "The rule applies, and it held."
    },
    {
     "type": "string",
     "const": "fail",
     "description": "The rule applies, and it was violated."
    },
    {
     "type": "string",
     "const": "not_relevant",
     "description": "The rule does not apply to the change."
    }
   ],
   "description": "What one judge found, in the words `Outcome` has for it."
  },
  "Votes": {
   "type": "object",
   "properties": {
    "total": {
     "type": "integer",
     "format": "uint32",
     "minimum": 0,
     "description": "How many voted."
    },
    "hold": {
     "type": "integer",
     "format": "uint32",
     "minimum": 0,
     "description": "How many found that the rule held."
    }
   },
   "required": [
    "total",
    "hold"
   ],
   "description": "How the judges voted."
  },
  "RuleSet": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "repository": {
     "anyOf": [
      {
       "$ref": "#/$defs/RepositoryId"
      },
      {
       "type": "null"
      }
     ],
     "description": "The repository, as `host/owner/name`."
    },
    "sources": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Source"
     },
     "description": "Every file that declares or overrides one of the rules."
    },
    "agents": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Agent"
     }
    },
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleDefinition"
     },
     "description": "The rules, in config order."
    }
   },
   "required": [
    "schema_version",
    "repository",
    "sources",
    "agents",
    "rules"
   ],
   "description": "The rules one repository is judged by, complete on its own."
  },
  "RuleDefinition": {
   "type": "object",
   "properties": {
    "id": {
     "$ref": "#/$defs/RuleId"
    },
    "name": {
     "type": "string",
     "description": "The rule's name."
    },
    "description": {
     "type": "string",
     "description": "The invariant the judge evaluates."
    },
    "agent": {
     "type": "string",
     "description": "The name of the agent that judges it."
    },
    "judges": {
     "type": "integer",
     "format": "uint32",
     "minimum": 0,
     "description": "How many independent judges vote on it."
    },
    "files": {
     "$ref": "#/$defs/RuleFiles",
     "description": "The files it covers."
    },
    "relevance": {
     "$ref": "#/$defs/Relevance",
     "description": "`true` when it is always judged, `false` when never, else the condition\nthe judge decides first."
    },
    "rationale": {
     "type": "boolean",
     "description": "Whether the judge must give its reasoning."
    },
    "require_line_attribution": {
     "type": "boolean",
     "description": "Whether every violation must name a file and a line."
    },
    "source": {
     "$ref": "#/$defs/Source",
     "description": "The file that declares it."
    },
    "line": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "Where in that file, counted from 1."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read that line."
    },
    "overrides": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleOverride"
     },
     "description": "The fields other configs changed, in the order they were applied."
    },
    "digest": {
     "$ref": "#/$defs/Digest"
    }
   },
   "required": [
    "id",
    "name",
    "description",
    "agent",
    "judges",
    "files",
    "relevance",
    "rationale",
    "require_line_attribution",
    "source",
    "line",
    "url",
    "overrides",
    "digest"
   ],
   "description": "One rule, as the judge is given it."
  },
  "RuleOverride": {
   "type": "object",
   "properties": {
    "field": {
     "$ref": "#/$defs/FieldName",
     "description": "The field's name, as a config spells it."
    },
    "source": {
     "$ref": "#/$defs/Source",
     "description": "The file that changed it."
    },
    "line": {
     "type": [
      "integer",
      "null"
     ],
     "format": "uint64",
     "minimum": 0,
     "description": "Where in that file, counted from 1."
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ],
     "description": "Where a person can read that line."
    }
   },
   "required": [
    "field",
    "source",
    "line",
    "url"
   ],
   "description": "One field of a rule that a config changed from what the rule's source says."
  },
  "FieldName": {
   "description": "The name of a rule's field, as a config spells it (`judges`). A later\nllmlint may give a rule others, which is no change to this document's\nshape.",
   "type": "string",
   "pattern": "^[a-z]+(?:_[a-z]+)*$"
  },
  "Relevance": {
   "anyOf": [
    {
     "type": "boolean",
     "description": "`true` (the default): always evaluate — the judge may not opt out.\n`false`: never evaluate — the rule is statically not applicable and is\nreported as not relevant without calling a judge."
    },
    {
     "type": "string",
     "description": "A natural-language condition describing when the rule applies. The judge\ndecides whether it holds for the change *before* evaluating the verdict,\nand reports the rule \"not relevant\" (with no verdict) when it does not."
    }
   ],
   "description": "When a rule should be evaluated. Mirrors the `description`/verdict split: a\nboolean is resolved deterministically by llmlint, a string is a\nnatural-language condition the judge decides about the change first."
  },
  "RuleFiles": {
   "type": "object",
   "properties": {
    "include": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Glob"
     }
    },
    "exclude": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Glob"
     },
     "description": "Taken from what `include` selects."
    }
   },
   "required": [
    "include",
    "exclude"
   ],
   "description": "The globs that say which files a rule covers."
  },
  "Glob": {
   "description": "A pattern that selects files by path.",
   "type": "string",
   "pattern": "\\S"
  },
  "Agent": {
   "type": "object",
   "properties": {
    "name": {
     "type": "string",
     "description": "The agent's name, `default` for the one a rule naming none gets."
    },
    "framing": {
     "type": "string",
     "description": "The reviewer context its prompt gives it, empty when it sets none."
    }
   },
   "required": [
    "name",
    "framing"
   ],
   "description": "An agent that judges rules."
  },
  "Recorded": {
   "oneOf": [
    {
     "type": "string",
     "const": "full",
     "description": "Everything these documents hold."
    },
    {
     "type": "string",
     "const": "outcomes-only",
     "description": "Its outcomes alone: an older llmlint recorded it."
    }
   ],
   "description": "How much of a run was recorded."
  },
  "CommandName": {
   "description": "The llmlint command that ran, as typed (`lint`, `lint-config`). A later\nllmlint may record others, which is no change to this document's shape.",
   "type": "string",
   "pattern": "^[a-z]+(?:-[a-z]+)*$"
  }
 }
};
