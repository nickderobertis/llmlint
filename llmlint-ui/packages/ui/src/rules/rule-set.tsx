import { Fragment, type ReactNode } from "react";
import { useRuleSet, useRules } from "../data/provider.tsx";
import type { RuleDefinition, RuleSet, Source } from "../data/types.ts";
import { counted } from "../shared/format.ts";
import { Asked } from "../shared/parts.tsx";
import { useEveryPage } from "../shared/questions.ts";
import { cx, type Styled } from "../shared/ui.tsx";
import { RuleCard } from "./card.tsx";
import { SourceName } from "./source.tsx";

/** The parts of a {@link RuleSetView} a consumer can class. */
export type RuleSetPart = "group" | "heading" | "list";

/** Props of {@link RuleSetView}. */
export interface RuleSetViewProps extends Styled<RuleSetPart> {
  /** The rule set; the one the provider's source holds when absent. */
  ruleSet?: RuleSet;
  /** Only these of its rules, in this order, by id, by name or as they are; every rule when absent. */
  rules?: readonly (RuleDefinition | string)[];
  /** Draws a rule in the product's own way; a `RuleCard` when absent. */
  renderRule?: (rule: RuleDefinition) => ReactNode;
}

/** The rules to show: those given, held by the source or read from it, narrowed to the ones chosen. */
function useChosenRules(ruleSet: RuleSet | undefined, rules: RuleSetViewProps["rules"]) {
  const held = useRuleSet();
  const own = (ruleSet ?? held)?.rules;
  const given = rules?.filter((rule): rule is RuleDefinition => typeof rule !== "string");
  const ready = own ?? (given && given.length === rules?.length ? given : undefined);
  // A live source is asked for every rule it knows, which is where the chosen ones are found.
  const asked = useRules(ready ? undefined : {});
  useEveryPage(asked);
  const known = ready ?? asked.pages.flatMap((page) => page.rows.map((row) => row.definition));
  const chosen = rules
    ? rules.flatMap((rule) => {
        if (typeof rule !== "string") return [rule];
        const found = known.find((each) => each.id === rule) ?? known.find((each) => each.name === rule);
        return found ? [found] : [];
      })
    : known;
  return { chosen, ready, asked };
}

/** Rules grouped by the file that declares them, each source with its version. */
export function RuleSetView({ ruleSet, rules, renderRule, className, classNames }: RuleSetViewProps): ReactNode {
  const { chosen, ready, asked } = useChosenRules(ruleSet, rules);
  if (chosen.length === 0) {
    return ready || (asked.data && !asked.hasMore) ? (
      <p className="llmlint-quiet">No rules here</p>
    ) : (
      <Asked asked={asked} what="the rules" />
    );
  }
  return (
    <div className={cx("llmlint-view llmlint-rule-set", className)}>
      {!ready && asked.error ? <Asked asked={asked} what="the rules" /> : null}
      {groupBySource(chosen, (rule) => rule).map(({ source, rows }) => (
        <section key={source.id} className={cx("llmlint-rule-group", classNames?.group)}>
          <h2 className={cx("llmlint-group-heading", classNames?.heading)}>
            <SourceName source={source} /> <span className="llmlint-quiet">{counted(rows.length, "rule")}</span>
          </h2>
          <div className={cx("llmlint-rule-group-list", classNames?.list)}>
            {rows.map((rule) => (
              <Fragment key={rule.id}>{renderRule ? renderRule(rule) : <RuleCard rule={rule} />}</Fragment>
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}

/** `rows` by the source each one's rule comes from, sources in the order they first appear. */
export function groupBySource<Row>(
  rows: readonly Row[],
  ruleOf: (row: Row) => RuleDefinition,
): { source: Source; rows: Row[] }[] {
  const groups = new Map<string, { source: Source; rows: Row[] }>();
  for (const row of rows) {
    const { source } = ruleOf(row);
    const group = groups.get(source.id);
    if (group) group.rows.push(row);
    else groups.set(source.id, { source, rows: [row] });
  }
  return [...groups.values()];
}
