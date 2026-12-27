import type { Outcome } from "./generated/documents.ts";
import type { Location, OneOrMore, Settings } from "./generated/settings.ts";

/** Which rules to list. */
export interface RuleSetOptions extends Location {
  /** The config files to read, in place of those found from `cwd`. */
  readonly config?: OneOrMore<string> | undefined;
}

/** Which source of history to keep to. */
export interface SourceFilter {
  /** `local`, this machine's own history, or the name of a discovery plugin. */
  readonly discovered_by?: string | undefined;
}

/** Which runs count, each filter being the one of that name on the command line. */
export interface RunFilters extends SourceFilter {
  /** Any of these repositories, as `host/owner/name`. */
  readonly repository?: OneOrMore<string> | undefined;
  /** Runs carrying every one of these labels, as `KEY=VALUE`. */
  readonly label?: OneOrMore<string> | undefined;
  /** Runs this oneharness session judged in, by its name or a record's id. */
  readonly session?: string | undefined;
  /** What holds this text, in any letter case. */
  readonly search?: string | undefined;
  /** From this day or UTC moment on. With neither this nor `until`, the last 90 days. */
  readonly since?: string | undefined;
  /** Up to and including this day or UTC moment. */
  readonly until?: string | undefined;
}

/** Which evaluations count. */
export interface EvaluationFilters {
  /** Rules any of these files declares, by its id. */
  readonly source?: OneOrMore<string> | undefined;
  /** Any of these rules, by id or name. */
  readonly rule?: OneOrMore<string> | undefined;
  /** Rules that came out any of these ways. */
  readonly outcome?: OneOrMore<Outcome> | undefined;
}

/** Which page of a list to give. */
export interface Page {
  /** The `next_cursor` of the page before. */
  readonly cursor?: string | undefined;
  /** At most this many; 100 when left out. */
  readonly limit?: number | undefined;
}

export interface HistoryOverviewOptions extends Settings, RunFilters, EvaluationFilters {}

export interface HistoryRunsOptions extends Settings, RunFilters, EvaluationFilters, Page {
  readonly sort?: "newest" | "oldest" | "failed" | undefined;
}

export interface HistoryRulesOptions extends Settings, RunFilters, EvaluationFilters, Page {
  readonly sort?: "newest" | "name" | "failed" | "evaluated" | undefined;
}

export interface HistoryRuleOptions extends Settings, RunFilters, Pick<EvaluationFilters, "outcome">, Page {
  readonly sort?: "newest" | "oldest" | undefined;
}

export interface HistoryRefreshOptions extends Settings, SourceFilter {}

/** Which runs to remove: exactly one of `before`, `keep` and `run`. */
export type HistoryPruneOptions = Settings & {
  /** Only this repository's runs. */
  readonly repository?: string | undefined;
  /** Remove them. Without it they are only counted. */
  readonly yes?: boolean | undefined;
} & (
    | { /** Runs before this day or UTC moment. */ readonly before: string; keep?: undefined; run?: undefined }
    | {
        /** All but the newest this many of each repository. */ readonly keep: number;
        before?: undefined;
        run?: undefined;
      }
    | { /** These runs, by id. */ readonly run: OneOrMore<string>; before?: undefined; keep?: undefined }
  );
