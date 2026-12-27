import type { Location, OneOrMore, Settings as WithDirectory } from "./generated/settings.ts";

/** Any other setting of llmlint-test's. */
export interface AnySetting {
  /** Settings as `path=value`, each above the environment and the settings files. */
  readonly set?: OneOrMore<string> | undefined;
}

/** What every question about past suite runs takes. It covers every repository, so it is asked from no directory. */
export interface Settings extends Omit<WithDirectory, "cwd">, AnySetting {}

/** Which cases to make examples of, and of which rules. */
export interface RuleExamplesOptions extends Pick<Location, "program" | "cwd">, AnySetting {
  /** The settings file, in place of the `llmlint-test.yaml` in `cwd`. */
  readonly config?: string | undefined;
  /** Any of these cases, by name or by a glob over names. */
  readonly cases?: OneOrMore<string> | undefined;
  /** Any of these rules, by name. */
  readonly rule?: OneOrMore<string> | undefined;
}

/** Which source of suite runs to keep to. */
export interface SourceFilter {
  /** `local`, this machine's own suite runs, or the name of a discovery plugin. */
  readonly discovered_by?: string | undefined;
}

/** Which runs of cases count. */
export interface CaseFilters extends SourceFilter {
  /** Any of these repositories, as `host/owner/name`, or by directory where one has no hosted `origin`. */
  readonly repository?: OneOrMore<string> | undefined;
  /** Those that ended any of these ways: `passed`, `failed`, `refused` or `errored`. */
  readonly status?: OneOrMore<string> | undefined;
  /** Those that answered as expected, or those that did not. */
  readonly as_expected?: "yes" | "no" | undefined;
  /** From this day or UTC moment on. */
  readonly since?: string | undefined;
  /** Up to and including this day or UTC moment. */
  readonly until?: string | undefined;
}

/** What a list is looked through for. */
export interface Search {
  /** What holds this text, in any letter case. */
  readonly search?: string | undefined;
}

/** Which page of a list to give. */
export interface Page {
  /** The `next_cursor` of the page before. */
  readonly cursor?: string | undefined;
  /** At most this many; 100 when left out. */
  readonly limit?: number | undefined;
}

export interface TestSuitesOptions extends Settings, CaseFilters, Search, Page {
  /** Those with a case that expects something of any of these rules, by id or name. */
  readonly rule?: OneOrMore<string> | undefined;
  readonly sort?: "newest" | "oldest" | "unexpected" | undefined;
}

export interface TestCasesOptions extends Settings, CaseFilters, Search, Page {
  /** Cases that expect something of any of these rules, by id or name. */
  readonly rule?: OneOrMore<string> | undefined;
  readonly sort?: "unexpected" | "newest" | "oldest" | "name" | undefined;
}

export interface TestCaseOptions extends Settings, Omit<CaseFilters, "repository">, Page {
  /** The case's repository, where two have a case of the name. */
  readonly repository?: string | undefined;
  readonly sort?: "newest" | "oldest" | undefined;
}

export interface TestEvaluationsOptions extends Settings, CaseFilters, Search, Page {
  /** The rule, by its id, or by its name where only one rule has it. */
  readonly rule: string;
  readonly sort?: "newest" | "oldest" | undefined;
}

/** A lint run by the judge's session in place of its case. */
export interface TestRunOptions extends Settings {
  /** The oneharness session a judge answered in, by its name or a record's id. */
  readonly session: string;
}

export interface TestRefreshOptions extends Settings, SourceFilter {}

/** Which suite runs to remove: exactly one of `before`, `keep` and `suite`. */
export type TestPruneOptions = Settings & {
  /** Only this repository's. */
  readonly repository?: string | undefined;
  /** Remove them. Without it they are only counted. */
  readonly yes?: boolean | undefined;
} & (
    | { /** Suite runs before this day or UTC moment. */ readonly before: string; keep?: undefined; suite?: undefined }
    | {
        /** All but the newest this many of each repository. */ readonly keep: number;
        before?: undefined;
        suite?: undefined;
      }
    | { /** These suite runs, by id. */ readonly suite: OneOrMore<string>; before?: undefined; keep?: undefined }
  );
