import type { Case as AskedCase } from "@llmlint/typescript-tools";
import { type Machine, type Name, plugin, RULE, SINCE, THEIR_RULE, THERE } from "./machine.ts";

type Options = Record<string, unknown>;

/** One question of llmlint-test's. */
export interface Case extends AskedCase {
  readonly function: Name;
}

/** Every question with every option it takes. */
export function cases({ history, shop, notes, suites, judge, at }: Machine, cursors: Record<string, string>): Case[] {
  const all = { dir: history, discovery: [plugin()] };
  const dated = { ...all, since: SINCE };
  const own = { ...all, discovery: [] };
  const found: Case[] = [];
  const add = (name: Name, operands: Case["operands"], options: Options, unlike: Case["unlike"], changes = false) =>
    found.push({ function: name, operands, options, unlike, changes });

  add("rule_examples", [], { cwd: shop }, { cwd: notes });
  add("rule_examples", [], { cwd: shop, cases: "float-price" }, { cwd: shop });
  add("rule_examples", [], { cwd: shop, cases: ["float-*", "cents"], rule: "names_are_words" }, { cwd: shop });
  add("rule_examples", [], { cwd: shop, rule: ["money_is_exact", "names_are_words"], cases: "cents" }, { cwd: shop });
  const other = { cwd: shop, config: `${shop}/gone/llmlint-test.yaml`, cases: "kept" };
  add("rule_examples", [], other, { cwd: shop });
  add("rule_examples", [], { cwd: shop, set: 'cases=["gone/cases.yaml"]', cases: "kept" }, { cwd: shop });

  // The settings of every question about history: where it is asked, and of whom.
  const asked: [Name, Case["operands"], Case["operands"], Options, Options?][] = [
    ["test_suites", [], [], { since: SINCE }],
    ["test_cases", [], [], { since: SINCE }],
    ["test_case", ["cents"], ["split"], { since: SINCE }],
    ["test_evaluations", [], [], { since: SINCE, rule: RULE }, { since: SINCE, rule: THEIR_RULE }],
    ["test_suite", [suites.wrong], [THERE], {}],
    ["test_run", [suites.wrong, "cents"], [THERE, "split"], {}],
    ["test_diff", [suites.wrong, "cents"], [THERE, "split"], {}],
    ["test_conversation", [suites.wrong, "cents", 0], [THERE, "split", 0], {}],
    ["test_usage", [], [], {}],
  ];
  const nowhere = `history.dir=${at("nothing-here")}`;
  const registering = `history.discovery=${JSON.stringify([plugin()])}`;
  for (const [name, here, there, options, theirs = options] of asked) {
    const none = { set: nowhere, ...options };
    add(name, here, { ...own, ...options }, none);
    add(name, here, { set: ["history.discovery=[]", `history.dir=${history}`], ...options }, none);
    // What has a name of its own wins over the same in `set`.
    add(name, here, { ...own, set: [nowhere, registering], ...options }, none);
    add(name, there, { ...all, ...theirs }, { ...own, ...theirs });
    add(name, there, { ...all, ...theirs, refresh: true }, { ...all, ...theirs }, true);
  }
  add("test_run", [], { ...own, session: judge }, { ...own, session: "another" });
  add("test_prune", [], { ...own, keep: 0 }, { set: nowhere, keep: 0 });
  add("test_prune", [], { set: `history.dir=${history}`, keep: 0 }, { set: nowhere, keep: 0 });
  // A plugin's suite run is nobody's to remove, which is known once the plugin gave it.
  add("test_prune", [], { ...all, suite: THERE }, { ...own, suite: THERE });
  add("test_prune", [], { ...all, suite: THERE, refresh: true }, { ...all, suite: THERE }, true);
  add("test_refresh", [], all, own, true);
  add("test_refresh", [], own, all, true);
  add("test_refresh", [], { ...all, discovered_by: "local" }, all, true);
  add("test_refresh", [], { ...own, set: registering }, null, true);
  // Asking twice reads the same in the document.
  add("test_refresh", [], { ...all, refresh: true }, null, true);

  const filters: Options[] = [
    { status: "failed" },
    { status: ["passed", "errored"] },
    { as_expected: "yes" },
    { as_expected: "no" },
    { since: "2100-01-01" },
    { until: "2026-06-30" },
    { discovered_by: "local" },
  ];
  const lists: Options[] = [
    ...filters,
    { repository: "github.com/acme/notes" },
    { repository: ["github.com/acme/shop", "github.com/acme/notes"] },
    { search: "FLOAT-price" },
  ];
  const rules: Options[] = [{ rule: "money_is_exact" }, { rule: ["links_resolve", RULE] }];
  for (const name of ["test_suites", "test_cases"] as const) {
    for (const narrower of [...lists, ...rules]) add(name, [], { ...dated, ...narrower }, dated);
  }
  const twice = { ...dated, rule: "money_is_exact" };
  for (const narrower of lists) {
    if ("discovered_by" in narrower) continue;
    const { repository } = narrower;
    const others = Array.isArray(repository) ? { repository: ["github.com/acme/docs", "github.com/acme/notes"] } : {};
    add("test_evaluations", [], { ...twice, ...narrower, ...others }, twice);
  }
  add("test_evaluations", [], { ...dated, rule: THEIR_RULE, discovered_by: "local" }, { ...dated, rule: THEIR_RULE });
  for (const narrower of filters) {
    if (!("discovered_by" in narrower)) add("test_case", ["cents"], { ...dated, ...narrower }, dated);
  }
  add("test_case", ["split"], { ...dated, discovered_by: "local" }, dated);
  add("test_case", ["cents"], { ...dated, repository: "github.com/acme/notes" }, dated);

  const sorted: [Name, Case["operands"], Options, string[]][] = [
    ["test_suites", [], dated, ["oldest", "unexpected"]],
    ["test_cases", [], dated, ["newest", "oldest", "name"]],
    ["test_case", ["cents"], dated, ["oldest"]],
    ["test_evaluations", [], twice, ["oldest"]],
  ];
  for (const [name, operands, options, sorts] of sorted) {
    for (const sort of sorts) add(name, operands, { ...options, sort }, options);
    add(name, operands, { ...options, sort: "newest", limit: 1 }, options);
    add(name, operands, { ...options, limit: 1, cursor: cursors[name] }, { ...options, limit: 1 });
  }

  add("test_prune", [], { ...own, before: "2100-01-01" }, { ...own, before: SINCE });
  add("test_prune", [], { ...own, keep: 1 }, { ...own, keep: 0 });
  add("test_prune", [], { ...own, suite: suites.wrong }, { ...own, suite: [suites.wrong, suites.right] });
  add("test_prune", [], { ...own, suite: [suites.wrong, suites.right] }, { ...own, suite: suites.wrong });
  add("test_prune", [], { ...own, keep: 0, repository: "github.com/acme/shop" }, { ...own, keep: 0 });
  add("test_prune", [], { ...own, keep: 1, yes: true }, { ...own, keep: 1 }, true);
  return found;
}
