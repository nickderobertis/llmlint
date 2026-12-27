import { JUDGED, type Machine, type Name, plugin, SHARED_RULE, SINCE } from "./machine.ts";

type Options = Record<string, unknown>;

/** One question every SDK is asked, and the command line beside them. */
export interface Case {
  readonly function: Name;
  readonly operands: (string | number)[];
  readonly options: Options;
  /** Options that give another answer, so that one an SDK drops cannot pass; `null` where nothing in the document can tell. */
  readonly unlike: Options | null;
  /** It changes the history, so each asker has a copy of its own. */
  readonly changes?: boolean;
}

/** Every question with every option it takes. */
export function cases({ history, shop, notes, runs, at }: Machine, cursors: Record<string, string>): Case[] {
  const all = { dir: history, discovery: [plugin()] };
  const dated = { ...all, since: SINCE };
  const other = { ...all, discovery: [] };
  const found: Case[] = [];
  const add = (name: Name, operands: Case["operands"], options: Options, unlike: Case["unlike"], changes = false) =>
    found.push({ function: name, operands, options, unlike, changes });

  add("rule_set", [], { cwd: shop }, { cwd: at("home") });
  add("rule_set", [], { cwd: shop, config: [at("strict.yml")] }, { cwd: shop });
  // The rules come from the configs, so no history is opened.
  add("rule_set", [], { cwd: shop, dir: history }, null);

  // The settings of every question about history: where it is asked, and of whom.
  const asked: [Name, Case["operands"], Case["operands"], Options][] = [
    ["history_overview", [], [], { since: SINCE }],
    ["history_runs", [], [], { since: SINCE }],
    ["history_rules", [], [], { since: SINCE }],
    ["history_rule", ["money_is_exact"], [SHARED_RULE], { since: SINCE }],
    ["history_run", ["latest"], [JUDGED], {}],
    ["history_diff", ["latest"], [JUDGED], {}],
    ["history_conversation", ["latest", 0], [JUDGED, 0], {}],
    ["history_usage", [], [], {}],
  ];
  for (const [name, here, there, options] of asked) {
    add(name, here, { ...other, ...options }, { discovery: [], ...options });
    add(name, here, { discovery: [], cwd: notes, ...options }, { discovery: [], ...options });
    add(name, there, { ...all, ...options }, { ...other, ...options });
    add(name, there, { ...all, ...options, refresh: true }, { ...all, ...options }, true);
  }
  add("history_prune", [], { ...other, keep: 0 }, { discovery: [], keep: 0 });
  add("history_prune", [], { discovery: [], cwd: notes, keep: 0 }, { discovery: [], keep: 0 });
  // A plugin's run is nobody's to remove, which is known once the plugin gave it.
  add("history_prune", [], { ...all, run: [JUDGED] }, { ...other, run: [JUDGED] });
  add("history_prune", [], { ...all, run: [JUDGED], refresh: true }, { ...all, run: [JUDGED] }, true);
  add("history_refresh", [], all, other, true);
  add("history_refresh", [], other, all, true);
  add("history_refresh", [], { ...all, discovered_by: "local" }, all, true);
  // Asking twice, or in another place, reads the same in the document.
  add("history_refresh", [], { ...all, cwd: notes, refresh: true }, null, true);

  const runFilters: [Options, Options?][] = [
    [{ repository: "github.com/acme/shop" }],
    [{ repository: ["github.com/acme/shop", "github.com/acme/notes"] }],
    [{ label: "turn=1" }],
    [{ label: ["turn=1", "turn=2"] }],
    [{ session: cursors.session }],
    [{ search: "FLOAT" }, { search: "money" }],
    [{ since: "2100-01-01" }],
    [{ until: "2026-06-30" }],
    [{ discovered_by: "local" }],
  ];
  const evaluationFilters: [Options, Options?][] = [
    [{ source: "github.com/acme/shop/llmlint.yml" }],
    [{ rule: "money_is_exact" }],
    [{ rule: ["money_is_exact", SHARED_RULE] }],
    [{ outcome: "fail" }],
    [{ outcome: ["fail", "errored"] }],
  ];
  for (const name of ["history_overview", "history_runs", "history_rules"] as const) {
    for (const [narrower, searched] of [...runFilters, ...evaluationFilters]) {
      const options = name === "history_rules" || !searched ? narrower : { search: "shop" };
      add(name, [], { ...dated, ...options }, dated);
    }
  }
  // The one rule both runs of its repository judged.
  const ruleFilters = runFilters.map(([narrower]) =>
    "repository" in narrower ? { repository: [narrower.repository, "github.com/acme/docs"].flat().slice(1) } : narrower,
  );
  for (const narrower of [...ruleFilters, { outcome: "fail" }]) {
    if (!("discovered_by" in narrower)) add("history_rule", ["money_is_exact"], { ...dated, ...narrower }, dated);
  }
  add("history_rule", [SHARED_RULE], { ...dated, discovered_by: "local" }, dated);

  const lists: [Name, Case["operands"], string[]][] = [
    ["history_runs", [], ["oldest", "failed"]],
    ["history_rules", [], ["name", "failed", "evaluated"]],
    ["history_rule", ["money_is_exact"], ["oldest"]],
  ];
  for (const [name, operands, sorts] of lists) {
    for (const sort of sorts) add(name, operands, { ...dated, sort }, dated);
    add(name, operands, { ...dated, sort: "newest", limit: 1 }, dated);
    add(name, operands, { ...dated, limit: 1, cursor: cursors[name] }, { ...dated, limit: 1 });
  }

  add("history_prune", [], { ...other, before: "2100-01-01" }, { ...other, before: SINCE });
  add("history_prune", [], { ...other, keep: 1 }, { ...other, keep: 0 });
  add("history_prune", [], { ...other, run: runs.failed }, { ...other, run: [runs.failed, runs.lost] });
  add("history_prune", [], { ...other, keep: 0, repository: "github.com/acme/shop" }, { ...other, keep: 0 });
  add("history_prune", [], { ...other, keep: 1, yes: true }, { ...other, keep: 1 }, true);
  return found;
}
