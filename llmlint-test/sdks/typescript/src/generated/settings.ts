/* Generated from tools/typescript/src/settings.ts. Do not edit. */
/** A program that adds runs and rules recorded somewhere else to this machine's own. */
export interface DiscoveryPlugin {
  /** What its runs are listed as discovered by. */
  readonly name: string;
  /** The program and its arguments, run with no shell. */
  readonly command: readonly string[];
  /** The names of the environment variables it may see. */
  readonly env?: readonly string[] | undefined;
}

/** Where a question is asked, and of which program. */
export interface Location {
  /** The program to run, by path or by its name on `PATH`. */
  readonly program?: string | undefined;
  /** The directory its configuration is looked for from. */
  readonly cwd?: string | undefined;
  /** The history directory, above the environment and every config. */
  readonly dir?: string | undefined;
}

/** What every question about history takes. */
export interface Settings extends Location {
  /** The discovery plugins to answer over, above the environment and the config; empty for `local` alone. */
  readonly discovery?: readonly DiscoveryPlugin[] | undefined;
  /** Ask the discovery plugins for what is new first. */
  readonly refresh?: boolean | undefined;
}

export type OneOrMore<T> = T | readonly T[];
