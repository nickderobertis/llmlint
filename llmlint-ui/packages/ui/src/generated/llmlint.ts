// Written by scripts/generate.ts from tests/fixtures/document_schemas/bundle.json. Do not edit.
import type { SchemaBundle } from "../shared/check.ts";

export type SchemaName =
  | "history-overview"
  | "history-list"
  | "history-run"
  | "history-diff"
  | "history-conversation"
  | "history-rules"
  | "history-rule"
  | "history-usage"
  | "history-prune";

export const SCHEMAS: SchemaBundle<SchemaName> = {
 "properties": {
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
  }
 },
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
     ]
    },
    "sources": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Source"
     }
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
     }
    }
   },
   "required": [
    "schema_version",
    "repository",
    "sources",
    "agents",
    "rules"
   ]
  },
  "RepositoryId": {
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
     ]
    },
    "path": {
     "anyOf": [
      {
       "$ref": "#/$defs/FilePath"
      },
      {
       "type": "null"
      }
     ]
    },
    "ref": {
     "anyOf": [
      {
       "$ref": "#/$defs/Revision"
      },
      {
       "type": "null"
      }
     ]
    },
    "version": {
     "anyOf": [
      {
       "$ref": "#/$defs/DeclaredVersion"
      },
      {
       "type": "null"
      }
     ]
    },
    "pin": {
     "anyOf": [
      {
       "$ref": "#/$defs/VersionPin"
      },
      {
       "type": "null"
      }
     ]
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ]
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
   ]
  },
  "SourceId": {
   "type": "string",
   "pattern": "^(?:[^/:\\s]+(?::[0-9]+)?(?:/[^/\\r\\n]+){3,}|(?:https?|file)://[^\\r\\n]+|[a-z0-9-]+:(?:/|[A-Za-z]:[/\\\\]|\\\\\\\\)[^\\r\\n]*)$"
  },
  "SourceKind": {
   "oneOf": [
    {
     "type": "string",
     "const": "plugin"
    },
    {
     "type": "string",
     "const": "file"
    }
   ]
  },
  "FilePath": {
   "type": "string",
   "pattern": "\\S"
  },
  "Revision": {
   "type": "string",
   "pattern": "^\\S+$"
  },
  "DeclaredVersion": {
   "type": "string",
   "pattern": "^[0-9]+(?:\\.[0-9]+){0,2}$"
  },
  "VersionPin": {
   "type": "string",
   "pattern": "^[0-9]+(?:\\.[0-9]+){0,2}$"
  },
  "Url": {
   "type": "string"
  },
  "Agent": {
   "type": "object",
   "properties": {
    "name": {
     "type": "string"
    },
    "framing": {
     "type": "string"
    }
   },
   "required": [
    "name",
    "framing"
   ]
  },
  "RuleDefinition": {
   "type": "object",
   "properties": {
    "id": {
     "$ref": "#/$defs/RuleId"
    },
    "name": {
     "type": "string"
    },
    "description": {
     "type": "string"
    },
    "agent": {
     "type": "string"
    },
    "judges": {
     "type": "integer",
     "minimum": 0
    },
    "files": {
     "$ref": "#/$defs/RuleFiles"
    },
    "relevance": {
     "$ref": "#/$defs/Relevance"
    },
    "rationale": {
     "type": "boolean"
    },
    "require_line_attribution": {
     "type": "boolean"
    },
    "source": {
     "$ref": "#/$defs/Source"
    },
    "line": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 0
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ]
    },
    "overrides": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleOverride"
     }
    },
    "digest": {
     "$ref": "#/$defs/Digest"
    },
    "metadata": {
     "$ref": "#/$defs/RuleMetadata"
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
   ]
  },
  "RuleId": {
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
     }
    }
   },
   "required": [
    "include",
    "exclude"
   ]
  },
  "Glob": {
   "type": "string",
   "pattern": "\\S"
  },
  "Relevance": {
   "anyOf": [
    {
     "type": "boolean"
    },
    {
     "type": "string"
    }
   ]
  },
  "RuleOverride": {
   "type": "object",
   "properties": {
    "field": {
     "$ref": "#/$defs/FieldName"
    },
    "source": {
     "$ref": "#/$defs/Source"
    },
    "line": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 0
    },
    "url": {
     "anyOf": [
      {
       "$ref": "#/$defs/Url"
      },
      {
       "type": "null"
      }
     ]
    }
   },
   "required": [
    "field",
    "source",
    "line",
    "url"
   ]
  },
  "FieldName": {
   "type": "string",
   "pattern": "^[a-z]+(?:_[a-z]+)*$"
  },
  "Digest": {
   "type": "string",
   "pattern": "^[0-9a-f]{64}$"
  },
  "RuleMetadata": {
   "type": "object",
   "properties": {
    "docs": {
     "type": "object"
    }
   }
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
   ]
  },
  "Discovery": {
   "type": "object",
   "properties": {
    "name": {
     "$ref": "#/$defs/DiscoveryName"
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
     ]
    },
    "retry_after_seconds": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 0
    },
    "missing_env": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/VariableName"
     }
    },
    "last_reached": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ]
    },
    "more": {
     "type": "boolean"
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
   ]
  },
  "DiscoveryName": {
   "type": "string",
   "pattern": "^[^\\r\\n]+$"
  },
  "DiscoveryState": {
   "type": "string",
   "enum": [
    "ok",
    "unavailable"
   ]
  },
  "DiscoveryReason": {
   "oneOf": [
    {
     "type": "string",
     "const": "not-yet-reached"
    },
    {
     "type": "string",
     "const": "not-started"
    },
    {
     "type": "string",
     "const": "crashed"
    },
    {
     "type": "string",
     "const": "timed-out"
    },
    {
     "type": "string",
     "const": "invalid-answer"
    },
    {
     "type": "string",
     "const": "unsupported-version"
    },
    {
     "type": "string",
     "const": "config"
    },
    {
     "type": "string",
     "const": "auth"
    },
    {
     "type": "string",
     "const": "rate-limited"
    },
    {
     "type": "string",
     "const": "unavailable"
    }
   ]
  },
  "VariableName": {
   "type": "string",
   "pattern": "^[^=\\s\\x00]+$"
  },
  "Timestamp": {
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
     ]
    },
    "directory": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ]
    },
    "runs": {
     "type": "integer",
     "minimum": 0
    },
    "rules": {
     "type": "integer",
     "minimum": 0
    },
    "failing_rules": {
     "type": "integer",
     "minimum": 0
    },
    "last_run": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ]
    }
   },
   "required": [
    "repository",
    "directory",
    "runs",
    "rules",
    "failing_rules",
    "last_run"
   ]
  },
  "Directory": {
   "type": "string",
   "pattern": "^(?:/|[A-Za-z]:[/\\\\]|\\\\\\\\)"
  },
  "Totals": {
   "type": "object",
   "properties": {
    "runs": {
     "type": "integer",
     "minimum": 0
    },
    "rules": {
     "type": "integer",
     "minimum": 0
    },
    "failing_rules": {
     "type": "integer",
     "minimum": 0
    }
   },
   "required": [
    "runs",
    "rules",
    "failing_rules"
   ]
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
     ]
    },
    "total": {
     "type": "integer",
     "minimum": 0
    }
   },
   "required": [
    "schema_version",
    "discovery",
    "rows",
    "next_cursor",
    "total"
   ]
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
     ]
    },
    "directory": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ]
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
     ]
    },
    "labels": {
     "type": "object",
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     }
    },
    "harness_labels": {
     "type": "object",
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     }
    },
    "recorded": {
     "$ref": "#/$defs/Recorded"
    },
    "discovered_by": {
     "$ref": "#/$defs/DiscoveredBy"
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
   ]
  },
  "RunId": {
   "type": "string",
   "pattern": "^\\S+$"
  },
  "CommandName": {
   "type": "string",
   "pattern": "^[a-z]+(?:-[a-z]+)*$"
  },
  "ToolVersion": {
   "type": "string",
   "pattern": "^[0-9]+\\.[0-9]+\\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?$"
  },
  "Counts": {
   "type": "object",
   "properties": {
    "pass": {
     "type": "integer",
     "minimum": 0
    },
    "fail": {
     "type": "integer",
     "minimum": 0
    },
    "not_relevant": {
     "type": "integer",
     "minimum": 0
    },
    "skipped": {
     "type": "integer",
     "minimum": 0
    },
    "ignored": {
     "type": "integer",
     "minimum": 0
    },
    "errored": {
     "type": "integer",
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
   ]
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
     ]
    },
    "head": {
     "anyOf": [
      {
       "$ref": "#/$defs/CommitId"
      },
      {
       "type": "null"
      }
     ]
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
     ]
    },
    "files": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/DiffFile"
     }
    },
    "patch": {
     "type": "boolean"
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
   ]
  },
  "CommitId": {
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
     "minimum": 0
    },
    "removed": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 0
    }
   },
   "required": [
    "path",
    "added",
    "removed"
   ]
  },
  "LabelValue": {
   "type": "string",
   "pattern": "^[^\\x00-\\x1f\\x7f-\\x9f]{1,256}$"
  },
  "Recorded": {
   "oneOf": [
    {
     "type": "string",
     "const": "full"
    },
    {
     "type": "string",
     "const": "outcomes-only"
    }
   ]
  },
  "DiscoveredBy": {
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
     ]
    },
    "directory": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ]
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
     ]
    },
    "labels": {
     "type": "object",
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     }
    },
    "harness_labels": {
     "type": "object",
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     }
    },
    "recorded": {
     "$ref": "#/$defs/Recorded"
    },
    "discovered_by": {
     "$ref": "#/$defs/DiscoveredBy"
    },
    "rule_set": {
     "anyOf": [
      {
       "$ref": "#/$defs/RuleSet"
      },
      {
       "type": "null"
      }
     ]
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
     }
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
   ]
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
     ]
    },
    "judges": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Judge"
     }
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
     ]
    },
    "conversations": {
     "type": "array",
     "items": {
      "type": "integer",
      "minimum": 0
     }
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
   ]
  },
  "Outcome": {
   "oneOf": [
    {
     "type": "string",
     "const": "pass"
    },
    {
     "type": "string",
     "const": "fail"
    },
    {
     "type": "string",
     "const": "not_relevant"
    },
    {
     "type": "string",
     "const": "skipped"
    },
    {
     "type": "string",
     "const": "ignored"
    },
    {
     "type": "string",
     "const": "errored"
    }
   ]
  },
  "Votes": {
   "type": "object",
   "properties": {
    "total": {
     "type": "integer",
     "minimum": 0
    },
    "hold": {
     "type": "integer",
     "minimum": 0
    }
   },
   "required": [
    "total",
    "hold"
   ]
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
     }
    }
   },
   "required": [
    "outcome",
    "rationale",
    "violations"
   ]
  },
  "JudgeOutcome": {
   "oneOf": [
    {
     "type": "string",
     "const": "pass"
    },
    {
     "type": "string",
     "const": "fail"
    },
    {
     "type": "string",
     "const": "not_relevant"
    }
   ]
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
     ]
    },
    "line": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 0
    },
    "end_line": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 0
    },
    "message": {
     "type": [
      "string",
      "null"
     ]
    }
   },
   "required": [
    "file",
    "line",
    "end_line",
    "message"
   ]
  },
  "SkipReason": {
   "oneOf": [
    {
     "type": "string",
     "const": "no-files"
    },
    {
     "type": "string",
     "const": "all-files-ignored"
    },
    {
     "type": "string",
     "const": "never-relevant"
    }
   ]
  },
  "Conversation": {
   "type": "object",
   "properties": {
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleId"
     }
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
     ]
    },
    "project": {
     "anyOf": [
      {
       "$ref": "#/$defs/ProjectId"
      },
      {
       "type": "null"
      }
     ]
    },
    "history_dir": {
     "anyOf": [
      {
       "$ref": "#/$defs/Directory"
      },
      {
       "type": "null"
      }
     ]
    },
    "history_ids": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/HistoryRecordId"
     }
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
   ]
  },
  "HarnessName": {
   "type": "string",
   "pattern": "^\\S+$"
  },
  "ModelName": {
   "type": "string",
   "pattern": "\\S"
  },
  "SessionId": {
   "type": "string",
   "pattern": "^\\S+$"
  },
  "ProjectId": {
   "type": "string",
   "pattern": "\\S"
  },
  "HistoryRecordId": {
   "type": "string",
   "pattern": "^\\S+$"
  },
  "ConversationState": {
   "type": "string",
   "enum": [
    "recorded",
    "not-recorded"
   ]
  },
  "HistoryDiff": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "run": {
     "$ref": "#/$defs/RunId"
    },
    "diff": {
     "anyOf": [
      {
       "$ref": "#/$defs/DiffFacts"
      },
      {
       "type": "null"
      }
     ]
    },
    "patch": {
     "type": [
      "string",
      "null"
     ]
    },
    "unavailable": {
     "anyOf": [
      {
       "$ref": "#/$defs/Unavailable"
      },
      {
       "type": "null"
      }
     ]
    }
   },
   "required": [
    "schema_version",
    "run",
    "diff",
    "patch",
    "unavailable"
   ]
  },
  "Unavailable": {
   "oneOf": [
    {
     "type": "string",
     "const": "not-recorded"
    },
    {
     "type": "string",
     "const": "missing"
    },
    {
     "type": "string",
     "const": "unreadable"
    },
    {
     "type": "string",
     "const": "unreachable"
    }
   ]
  },
  "HistoryConversation": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "run": {
     "$ref": "#/$defs/RunId"
    },
    "index": {
     "type": "integer",
     "minimum": 0
    },
    "conversation": {
     "$ref": "#/$defs/Conversation"
    },
    "records": {
     "type": [
      "array",
      "null"
     ],
     "items": {}
    },
    "unavailable": {
     "anyOf": [
      {
       "$ref": "#/$defs/Unavailable"
      },
      {
       "type": "null"
      }
     ]
    }
   },
   "required": [
    "schema_version",
    "run",
    "index",
    "conversation",
    "records",
    "unavailable"
   ]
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
     ]
    },
    "total": {
     "type": "integer",
     "minimum": 0
    }
   },
   "required": [
    "schema_version",
    "discovery",
    "sources",
    "rows",
    "next_cursor",
    "total"
   ]
  },
  "SourceCounts": {
   "type": "object",
   "properties": {
    "source": {
     "$ref": "#/$defs/Source"
    },
    "rules": {
     "type": "integer",
     "minimum": 0
    },
    "counts": {
     "$ref": "#/$defs/Counts"
    }
   },
   "required": [
    "source",
    "rules",
    "counts"
   ]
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
     }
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
     }
    }
   },
   "required": [
    "definition",
    "repositories",
    "counts",
    "last_evaluated",
    "last_failed",
    "recent"
   ]
  },
  "RecentEvaluation": {
   "type": "object",
   "properties": {
    "run": {
     "$ref": "#/$defs/RunId"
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
   ]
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
     "$ref": "#/$defs/RuleDefinition"
    },
    "versions": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleVersion"
     }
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
     ]
    },
    "total": {
     "type": "integer",
     "minimum": 0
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
   ]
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
   ]
  },
  "Evaluation": {
   "type": "object",
   "properties": {
    "run": {
     "$ref": "#/$defs/RunId"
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
     ]
    },
    "diff": {
     "anyOf": [
      {
       "$ref": "#/$defs/DiffFacts"
      },
      {
       "type": "null"
      }
     ]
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
     ]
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
   ]
  },
  "HistoryUsage": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "directory": {
     "$ref": "#/$defs/Directory"
    },
    "bytes": {
     "type": "integer",
     "minimum": 0
    },
    "runs": {
     "type": "integer",
     "minimum": 0
    },
    "diff_bytes": {
     "type": "integer",
     "minimum": 0
    },
    "oldest": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ]
    },
    "newest": {
     "anyOf": [
      {
       "$ref": "#/$defs/Timestamp"
      },
      {
       "type": "null"
      }
     ]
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
   ]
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
     ]
    },
    "runs": {
     "type": "integer",
     "minimum": 0
    },
    "bytes": {
     "type": "integer",
     "minimum": 0
    }
   },
   "required": [
    "repository",
    "runs",
    "bytes"
   ]
  },
  "DiscoveredUsage": {
   "type": "object",
   "properties": {
    "name": {
     "$ref": "#/$defs/DiscoveryName"
    },
    "bytes": {
     "type": "integer",
     "minimum": 0
    }
   },
   "required": [
    "name",
    "bytes"
   ]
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
     "minimum": 0
    },
    "bytes": {
     "type": "integer",
     "minimum": 0
    },
    "applied": {
     "type": "boolean"
    }
   },
   "required": [
    "schema_version",
    "runs",
    "bytes",
    "applied"
   ]
  }
 }
};
