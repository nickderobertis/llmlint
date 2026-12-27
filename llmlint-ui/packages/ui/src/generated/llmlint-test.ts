// Written by scripts/generate.ts from llmlint-test/schemas/documents/bundle.json. Do not edit.
import type { SchemaBundle } from "../shared/check.ts";

export type SchemaName =
  | "test-suites"
  | "test-suite"
  | "test-cases"
  | "test-case"
  | "test-evaluations"
  | "test-lint"
  | "test-usage"
  | "test-prune";

export const SCHEMAS: SchemaBundle<SchemaName> = {
 "properties": {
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
  }
 },
 "$defs": {
  "RuleId": {
   "type": "string",
   "pattern": "^[^\\r\\n]*#[A-Za-z][A-Za-z0-9_]*$"
  },
  "Verdict": {
   "oneOf": [
    {
     "type": "string",
     "const": "pass"
    },
    {
     "type": "string",
     "const": "fail"
    }
   ]
  },
  "RepositoryId": {
   "type": "string",
   "pattern": "^[^/\\s]+(?:/[^/\\s]+){2,}$"
  },
  "Url": {
   "type": "string"
  },
  "FilePath": {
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
     "type": "string"
    }
   },
   "required": [
    "path",
    "start",
    "end",
    "side",
    "text"
   ]
  },
  "Position": {
   "type": "object",
   "properties": {
    "line": {
     "type": "integer",
     "minimum": 0
    },
    "column": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 0
    }
   },
   "required": [
    "line",
    "column"
   ]
  },
  "Side": {
   "oneOf": [
    {
     "type": "string",
     "const": "after"
    },
    {
     "type": "string",
     "const": "before"
    }
   ]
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
    "tool_version": {
     "$ref": "#/$defs/ToolVersion"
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
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     }
    },
    "case_count": {
     "type": "integer",
     "minimum": 0
    },
    "passed_count": {
     "type": "integer",
     "minimum": 0
    },
    "discovered_by": {
     "$ref": "#/$defs/DiscoveredBy"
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
   ]
  },
  "SuiteId": {
   "type": "string",
   "pattern": "^\\S+$"
  },
  "Directory": {
   "type": "string",
   "pattern": "^(?:/|[A-Za-z]:[/\\\\]|\\\\\\\\)"
  },
  "ToolVersion": {
   "type": "string",
   "pattern": "^[0-9]+\\.[0-9]+\\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?$"
  },
  "LabelValue": {
   "type": "string",
   "pattern": "^[^\\x00-\\x1f\\x7f-\\x9f]{1,256}$"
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
    "tool_version": {
     "$ref": "#/$defs/ToolVersion"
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
     "patternProperties": {
      "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$": {
       "$ref": "#/$defs/LabelValue"
      }
     }
    },
    "case_count": {
     "type": "integer",
     "minimum": 0
    },
    "passed_count": {
     "type": "integer",
     "minimum": 0
    },
    "discovered_by": {
     "$ref": "#/$defs/DiscoveredBy"
    },
    "cases": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/CaseRun"
     }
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
   ]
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
     ]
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
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 1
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
    "status": {
     "$ref": "#/$defs/CaseStatus"
    },
    "reason": {
     "type": [
      "string",
      "null"
     ]
    },
    "passed": {
     "type": "boolean"
    },
    "seconds": {
     "type": "number"
    },
    "lint_run": {
     "anyOf": [
      {
       "$ref": "#/$defs/RunId"
      },
      {
       "type": "null"
      }
     ]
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
   ]
  },
  "CaseStatus": {
   "type": "string",
   "pattern": "^[a-z]+(?:-[a-z]+)*$"
  },
  "RunId": {
   "type": "string",
   "pattern": "^\\S+$"
  },
  "CaseConversation": {
   "type": "object",
   "properties": {
    "index": {
     "type": "integer",
     "minimum": 0
    },
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleId"
     }
    },
    "state": {
     "$ref": "#/$defs/ConversationState"
    }
   },
   "required": [
    "index",
    "rules",
    "state"
   ]
  },
  "ConversationState": {
   "type": "string",
   "enum": [
    "recorded",
    "not-recorded"
   ]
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
     ]
    },
    "actual": {
     "anyOf": [
      {
       "$ref": "#/$defs/Outcome"
      },
      {
       "type": "null"
      }
     ]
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
    "reason": {
     "type": [
      "string",
      "null"
     ]
    },
    "cited": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/Place"
     }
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
     ]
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
     ]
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
     ]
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
     ]
    }
   ]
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
     ]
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
    "name",
    "source",
    "url"
   ]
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
     ]
    },
    "subject": {
     "type": [
      "string",
      "null"
     ]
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
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 1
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
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleRef"
     }
    },
    "status": {
     "$ref": "#/$defs/CaseStatus"
    },
    "passed": {
     "type": "boolean"
    },
    "last_run": {
     "$ref": "#/$defs/Timestamp"
    },
    "recent": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RecentCase"
     }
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
   ]
  },
  "RecentCase": {
   "type": "object",
   "properties": {
    "suite": {
     "$ref": "#/$defs/SuiteId"
    },
    "timestamp": {
     "$ref": "#/$defs/Timestamp"
    },
    "status": {
     "$ref": "#/$defs/CaseStatus"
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
   ]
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
     ]
    },
    "subject": {
     "type": [
      "string",
      "null"
     ]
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
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 1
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
    "rules": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RuleRef"
     }
    },
    "status": {
     "$ref": "#/$defs/CaseStatus"
    },
    "passed": {
     "type": "boolean"
    },
    "last_run": {
     "$ref": "#/$defs/Timestamp"
    },
    "recent": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/RecentCase"
     }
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
   ]
  },
  "CaseRunInSuite": {
   "type": "object",
   "properties": {
    "suite": {
     "$ref": "#/$defs/SuiteId"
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
     ]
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
     "pattern": "^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"
    },
    "pull_request": {
     "type": [
      "integer",
      "null"
     ],
     "minimum": 1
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
    "status": {
     "$ref": "#/$defs/CaseStatus"
    },
    "reason": {
     "type": [
      "string",
      "null"
     ]
    },
    "passed": {
     "type": "boolean"
    },
    "seconds": {
     "type": "number"
    },
    "lint_run": {
     "anyOf": [
      {
       "$ref": "#/$defs/RunId"
      },
      {
       "type": "null"
      }
     ]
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
   ]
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
     }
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
    "rule",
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
  "Digest": {
   "type": "string",
   "pattern": "^[0-9a-f]{64}$"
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
  "TestEvaluation": {
   "type": "object",
   "properties": {
    "suite": {
     "$ref": "#/$defs/SuiteId"
    },
    "case": {
     "type": "string",
     "pattern": "\\S"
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
     ]
    },
    "files": {
     "type": "array",
     "items": {
      "$ref": "#/$defs/FilePath"
     }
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
   ]
  },
  "TestLint": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "suite": {
     "$ref": "#/$defs/SuiteId"
    },
    "case": {
     "type": "string",
     "pattern": "\\S"
    },
    "what": {
     "$ref": "#/$defs/LintPart"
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
     ]
    },
    "needs": {
     "anyOf": [
      {
       "$ref": "#/$defs/ToolVersion"
      },
      {
       "type": "null"
      }
     ]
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
   ]
  },
  "LintPart": {
   "oneOf": [
    {
     "type": "string",
     "const": "run"
    },
    {
     "type": "string",
     "const": "diff"
    },
    {
     "type": "string",
     "const": "conversation"
    }
   ]
  },
  "LlmlintRun": {
   "type": "object",
   "x-llmlint-schema": "history-run"
  },
  "LlmlintDiff": {
   "type": "object",
   "x-llmlint-schema": "history-diff"
  },
  "LlmlintConversation": {
   "type": "object",
   "x-llmlint-schema": "history-conversation"
  },
  "LintUnavailable": {
   "oneOf": [
    {
     "type": "string",
     "const": "no-lint-run"
    },
    {
     "type": "string",
     "const": "missing"
    },
    {
     "type": "string",
     "const": "older-llmlint"
    },
    {
     "type": "string",
     "const": "unreachable"
    }
   ]
  },
  "TestUsage": {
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
    "suites": {
     "type": "integer",
     "minimum": 0
    },
    "lint_bytes": {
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
   ]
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
     ]
    },
    "suites": {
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
    "suites",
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
  "TestPrune": {
   "type": "object",
   "properties": {
    "schema_version": {
     "type": "integer",
     "const": 1
    },
    "suites": {
     "type": "integer",
     "minimum": 0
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
    "suites",
    "runs",
    "bytes",
    "applied"
   ]
  }
 }
};
