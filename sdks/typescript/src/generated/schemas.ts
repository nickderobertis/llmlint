/* Generated from the tool's schema bundle. Do not edit. */
export const SCHEMAS: object = {
 "$schema": "https://json-schema.org/draft/2020-12/schema",
 "title": "Documents",
 "description": "Every llmlint document, by name.",
 "type": "object",
 "properties": {
  "rule-set": {
   "$ref": "#/$defs/RuleSet"
  },
  "history-overview": {
   "$ref": "#/$defs/HistoryOverview"
  },
  "history-list": {
   "$ref": "#/$defs/HistoryList"
  },
  "history-run": {
   "$ref": "#/$defs/HistoryRun"
  },
  "history-diff": {
   "$ref": "#/$defs/HistoryDiff"
  },
  "history-conversation": {
   "$ref": "#/$defs/HistoryConversation"
  },
  "history-rules": {
   "$ref": "#/$defs/HistoryRules"
  },
  "history-rule": {
   "$ref": "#/$defs/HistoryRule"
  },
  "history-usage": {
   "$ref": "#/$defs/HistoryUsage"
  },
  "history-prune": {
   "$ref": "#/$defs/HistoryPrune"
  },
  "history-refresh": {
   "$ref": "#/$defs/HistoryRefresh"
  },
  "discovery-request": {
   "$ref": "#/$defs/DiscoveryRequest"
  },
  "discovery-answer": {
   "$ref": "#/$defs/DiscoveryAnswer"
  }
 },
 "required": [
  "rule-set",
  "history-overview",
  "history-list",
  "history-run",
  "history-diff",
  "history-conversation",
  "history-rules",
  "history-rule",
  "history-usage",
  "history-prune",
  "history-refresh",
  "discovery-request",
  "discovery-answer"
 ],
 "$defs": {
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
  "RepositoryId": {
   "description": "A hosted repository, as `host/owner/name`. An owner may itself be nested\n(`host/group/team/name`).",
   "type": "string",
   "pattern": "^[^/\\s]+(?:/[^/\\s]+){2,}$"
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
  "FilePath": {
   "description": "A file's path as it was recorded: never blank, and otherwise unchecked,\nsince a file may have any name and a judge may misname one.",
   "type": "string",
   "pattern": "\\S"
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
  "Url": {
   "description": "A web address a person can open.",
   "type": "string",
   "pattern": "^https?://\\S+$"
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
    },
    "metadata": {
     "$ref": "#/$defs/RuleMetadata",
     "description": "What it says of itself for people and tools, which no judge is told and\n`digest` leaves out. Absent where its config gives none."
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
  "RuleId": {
   "description": "A rule's id: the id of the source that declares it, `#`, and its name.\nOne definition is one rule in every repository that uses it. Nothing\nstands before the `#` where the source was never recorded.",
   "type": "string",
   "pattern": "^[^\\r\\n]*#[A-Za-z][A-Za-z0-9_]*$"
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
  "Digest": {
   "description": "The SHA-256, in lowercase hexadecimal, of what a judge is told of a rule:\ntwo evaluations with one digest judged the same wording.",
   "type": "string",
   "pattern": "^[0-9a-f]{64}$"
  },
  "RuleMetadata": {
   "type": "object",
   "properties": {
    "docs": {
     "type": "object",
     "additionalProperties": true,
     "description": "The rule's documentation for people, exactly as its config gives it: any\nkeys, holding any JSON values. Absent where the config gives none."
    }
   },
   "description": "What a rule says of itself for people and tools, which no judge is told."
  },
  "HistoryOverview": {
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
    "repositories": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RepositoryOverview"
     }
    },
    "totals": {
     "$ref": "#/$defs/Totals"
    }
   },
   "required": [
    "schema_version",
    "discovery",
    "repositories",
    "totals"
   ],
   "description": "Every repository llmlint has run in."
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
  "RepositoryOverview": {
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
    "directory": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ],
     "description": "The directory of its latest run."
    },
    "runs": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "rules": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "Distinct rules evaluated."
    },
    "failing_rules": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "Rules whose latest evaluation failed."
    },
    "last_run": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ],
     "description": "When its latest run was."
    }
   },
   "required": [
    "repository",
    "directory",
    "runs",
    "rules",
    "failing_rules",
    "last_run"
   ],
   "description": "One repository llmlint has run in."
  },
  "Directory": {
   "description": "A directory's absolute path, on whichever platform recorded it.",
   "type": "string",
   "pattern": "^(?:/|[A-Za-z]:[/\\\\]|\\\\\\\\)"
  },
  "Totals": {
   "type": "object",
   "properties": {
    "runs": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "rules": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "Distinct rules evaluated."
    },
    "failing_rules": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "Rules whose latest evaluation failed."
    }
   },
   "required": [
    "runs",
    "rules",
    "failing_rules"
   ],
   "description": "What a set of repositories adds up to."
  },
  "HistoryList": {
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
      "$ref": "#/$defs/RunRow"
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
   "description": "A page of runs, newest first."
  },
  "RunRow": {
   "type": "object",
   "properties": {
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
    }
   },
   "required": [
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
    "discovered_by"
   ],
   "description": "One run of llmlint."
  },
  "RunId": {
   "description": "The id of one llmlint run.",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "CommandName": {
   "description": "The llmlint command that ran, as typed (`lint`, `lint-config`). A later\nllmlint may record others, which is no change to this document's shape.",
   "type": "string",
   "pattern": "^[a-z]+(?:-[a-z]+)*$"
  },
  "ToolVersion": {
   "description": "A released tool's version (`0.5.0`).",
   "type": "string",
   "pattern": "^[0-9]+\\.[0-9]+\\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?$"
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
  "CommitId": {
   "description": "A commit's full id, as git writes it: 40 (SHA-1) or 64 (SHA-256)\nlowercase hexadecimal digits.",
   "type": "string",
   "pattern": "^(?:[0-9a-f]{40}|[0-9a-f]{64})$"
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
  "LabelValue": {
   "description": "A label's value: 1 to 256 characters, none of them a control character.",
   "type": "string",
   "pattern": "^[^\\x00-\\x1f\\x7f-\\x9f]{1,256}$"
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
  "HarnessName": {
   "description": "A harness's name, as oneharness spells it (`claude-code`).",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "ModelName": {
   "description": "A model's name, as its harness spells it.",
   "type": "string",
   "pattern": "\\S"
  },
  "SessionId": {
   "description": "The harness's own id of a session.",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "ProjectId": {
   "description": "The project the harness's history files a session under.",
   "type": "string",
   "pattern": "\\S"
  },
  "HistoryRecordId": {
   "description": "The id of one record in the harness's history.",
   "type": "string",
   "pattern": "^\\S+$"
  },
  "ConversationState": {
   "type": "string",
   "enum": [
    "recorded",
    "not-recorded"
   ],
   "description": "Whether the harness kept a conversation."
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
  "HistoryRules": {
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
    "sources": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/SourceCounts"
     }
    },
    "rows": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleRow"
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
    "sources",
    "rows",
    "next_cursor",
    "total"
   ],
   "description": "A page of rules, with how each has fared."
  },
  "SourceCounts": {
   "type": "object",
   "properties": {
    "source": {
     "$ref": "#/$defs/Source"
    },
    "rules": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "How many of its rules were evaluated."
    },
    "counts": {
     "$ref": "#/$defs/Counts",
     "description": "Every evaluation of them."
    }
   },
   "required": [
    "source",
    "rules",
    "counts"
   ],
   "description": "A source and what its rules add up to."
  },
  "RuleRow": {
   "type": "object",
   "properties": {
    "definition": {
     "$ref": "#/$defs/RuleDefinition"
    },
    "repositories": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RepositoryId"
     },
     "description": "The repositories it was evaluated in."
    },
    "counts": {
     "$ref": "#/$defs/Counts"
    },
    "last_evaluated": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ]
    },
    "last_failed": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ]
    },
    "recent": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RecentEvaluation"
     },
     "description": "Its newest 20 evaluations, oldest first."
    }
   },
   "required": [
    "definition",
    "repositories",
    "counts",
    "last_evaluated",
    "last_failed",
    "recent"
   ],
   "description": "One rule and how it has fared."
  },
  "RecentEvaluation": {
   "type": "object",
   "properties": {
    "run": {
     "$ref": "#/$defs/RunId",
     "description": "The run's id."
    },
    "timestamp": {
     "$ref": "#/$defs/Timestamp"
    },
    "outcome": {
     "$ref": "#/$defs/Outcome"
    }
   },
   "required": [
    "run",
    "timestamp",
    "outcome"
   ],
   "description": "One evaluation of a rule, briefly."
  },
  "HistoryRule": {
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
    "definition": {
     "$ref": "#/$defs/RuleDefinition",
     "description": "The rule as last seen."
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
      "$ref": "#/$defs/Evaluation"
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
    "definition",
    "versions",
    "counts",
    "evaluations",
    "next_cursor",
    "total"
   ],
   "description": "One rule's history: a page of its evaluations, newest first."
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
  "Evaluation": {
   "type": "object",
   "properties": {
    "run": {
     "$ref": "#/$defs/RunId",
     "description": "The run's id."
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
    "diff": {
     "anyOf": [
      {
       "$ref": "#/$defs/DiffFacts"
      },
      {
       "type": "null"
      }
     ],
     "description": "The change judged."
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
    "run",
    "timestamp",
    "repository",
    "diff",
    "outcome",
    "rationale",
    "violations",
    "definition_digest"
   ],
   "description": "One evaluation of a rule."
  },
  "HistoryUsage": {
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
    "runs": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
    },
    "diff_bytes": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0,
     "description": "The part of `bytes` that kept diffs take."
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
     "description": "When the oldest run was; `null` when there is none."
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
     "description": "When the newest run was; `null` when there is none."
    },
    "repositories": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RepositoryUsage"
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
    "runs",
    "diff_bytes",
    "oldest",
    "newest",
    "repositories",
    "discovered"
   ],
   "description": "The disk history takes: this machine's own, and apart from it what is indexed\nfrom each discovery plugin."
  },
  "RepositoryUsage": {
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
    "runs": {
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
    "runs",
    "bytes"
   ],
   "description": "The disk one repository's history takes."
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
  "HistoryPrune": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "runs": {
     "type": "integer",
     "format": "uint64",
     "minimum": 0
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
    "runs",
    "bytes",
    "applied"
   ],
   "description": "What a prune removes."
  },
  "HistoryRefresh": {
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
  "DiscoveryRequest": {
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
     "description": "Asks for the runs recorded since `cursor`."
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
      "run": {
       "$ref": "#/$defs/RunId",
       "description": "The run's id."
      },
      "what": {
       "$ref": "#/$defs/ReadPart"
      },
      "index": {
       "type": [
        "integer",
        "null"
       ],
       "format": "uint32",
       "minimum": 0,
       "description": "Which of the run's `conversations`, from 0; `null` for a `diff`."
      }
     },
     "required": [
      "request",
      "schema_version",
      "run",
      "what",
      "index"
     ],
     "description": "Asks for the text behind one run it gave."
    }
   ],
   "description": "What llmlint writes to a discovery plugin, as one JSON document on its\nstandard input."
  },
  "DiscoveryCursor": {
   "description": "How far a discovery plugin has been read: its own word, given back as it\ncame.",
   "type": "string",
   "pattern": "\\S"
  },
  "ReadPart": {
   "oneOf": [
    {
     "type": "string",
     "const": "diff",
     "description": "Its diff: the answer holds a `history-diff`."
    },
    {
     "type": "string",
     "const": "conversation",
     "description": "One conversation: the answer holds a `history-conversation`."
    }
   ],
   "description": "What part of a run to read."
  },
  "DiscoveryAnswer": {
   "anyOf": [
    {
     "$ref": "#/$defs/DiscoveryRefusal"
    },
    {
     "$ref": "#/$defs/ReadDiff"
    },
    {
     "$ref": "#/$defs/ReadConversation"
    },
    {
     "$ref": "#/$defs/Discovered"
    }
   ],
   "description": "What a discovery plugin writes back, as one JSON document on its standard\noutput. Which answer it is shows in its members: `error` is read first, then\n`diff`, then `conversation`."
  },
  "DiscoveryRefusal": {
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
  "ReadDiff": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "diff": {
     "$ref": "#/$defs/HistoryDiff"
    }
   },
   "required": [
    "schema_version",
    "diff"
   ],
   "description": "The answer to a `read` of a `diff`."
  },
  "ReadConversation": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "conversation": {
     "$ref": "#/$defs/HistoryConversation"
    }
   },
   "required": [
    "schema_version",
    "conversation"
   ],
   "description": "The answer to a `read` of a `conversation`."
  },
  "Discovered": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "runs": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/HistoryRun"
     },
     "description": "Runs recorded since the request's `cursor`."
    },
    "rule_sets": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleSet"
     },
     "description": "The rules repositories are judged by, runs or none."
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
    "runs",
    "rule_sets",
    "cursor",
    "more"
   ],
   "description": "What a discovery plugin found: its answer to `discover`."
  }
 }
};
