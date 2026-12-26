import { RULES, RUN } from "@llmlint/ui-fixtures";

const LINT_RUN = "/cases/suites/suite-newest/bare_failure_text";

/** The address of each of the explorer's views, for the journeys that hold every one of them to something. */
export const VIEWS = {
  overview: "",
  rules: "/rules",
  "one rule": `/rules/${encodeURIComponent(RULES.errors.id)}`,
  runs: "/runs",
  "one run": `/runs/${RUN.six}`,
  "one conversation": `/runs/${RUN.six}/conversations/0`,
  "test cases": "/cases",
  "one test case": "/cases/case/github.example.com%2Facme%2Fstorefront/icon_only_button",
  "suite runs": "/cases/suites",
  "one lint run": LINT_RUN,
  "one lint run's conversation": `${LINT_RUN}/0`,
  storage: "/storage",
};
