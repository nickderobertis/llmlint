import type { ReactNode } from "react";
import { useRuleSet, useRules } from "../data/provider.tsx";
import type { RuleDefinition } from "../data/types.ts";
import { counted, listed } from "../shared/format.ts";
import { Hint } from "../shared/hint.tsx";
import { Answered } from "../shared/parts.tsx";
import { cx, OwnLink, type Styled } from "../shared/ui.tsx";
import { SourceLink, SourceName, sourceName } from "./source.tsx";

/** The parts of a {@link RuleCard} a consumer can class. */
export type RuleCardPart = "name" | "description" | "facts" | "overrides";

/** Props of {@link RuleCard}. */
export interface RuleCardProps extends Styled<RuleCardPart> {
  /** The rule, or the id of one the provider's source holds. */
  rule: RuleDefinition | string;
  /** How deep in the page its name stands as a heading; 3 by default. */
  level?: 2 | 3 | 4;
  /** Drawn at its end, such as examples of the rule. */
  children?: ReactNode;
}

/** The definition of a rule given whole, or by the id of one the provider holds, and the question its source is asked for any other. */
function useDefinition(rule: RuleDefinition | string) {
  const held = useRuleSet();
  const id = typeof rule === "string" ? rule : undefined;
  const known = id === undefined ? undefined : held?.rules.find((each) => each.id === id);
  const asked = useRules(id === undefined || known ? undefined : { rule: id, limit: 1 });
  return { id, given: typeof rule === "string" ? known : rule, asked };
}

/** A rule as a person reads it: its name, what it asks, where it is defined, what it covers and
 * what other configs changed of it. */
export function RuleCard({ rule, ...rest }: RuleCardProps): ReactNode {
  const { id, given, asked } = useDefinition(rule);
  if (given) return <Card rule={given} {...rest} />;
  return (
    <Answered asked={asked} what="the rule">
      {({ rows: [found] }) =>
        found ? (
          <Card rule={found.definition} {...rest} />
        ) : (
          <p className="llmlint-quiet">No rule is recorded under {id}</p>
        )
      }
    </Answered>
  );
}

function Card({
  rule,
  level = 3,
  children,
  className,
  classNames,
}: Omit<RuleCardProps, "rule"> & { rule: RuleDefinition }): ReactNode {
  const Heading = `h${level}` as const;
  return (
    <article className={cx("llmlint-view llmlint-rule-card", className)} aria-label={rule.name}>
      <Heading className={cx("llmlint-code-text llmlint-rule-name", classNames?.name)}>
        <OwnLink to={{ view: "rule", rule: rule.id }}>{rule.name}</OwnLink>
      </Heading>
      <p className={cx("llmlint-rule-description", classNames?.description)}>{rule.description}</p>
      <RuleFacts rule={rule} className={classNames?.facts} overridesClass={classNames?.overrides} />
      {children}
    </article>
  );
}

/** Where a rule is defined, what it covers, when it is judged and by whom, and its overrides. */
export function RuleFacts({
  rule,
  className,
  overridesClass,
}: {
  rule: RuleDefinition;
  className?: string | undefined;
  overridesClass?: string | undefined;
}): ReactNode {
  return (
    <dl className={cx("llmlint-facts", className)}>
      <dt>Source</dt>
      <dd>
        <SourceName source={rule.source} /> <SourceLink source={rule.source} line={rule.line} url={rule.url} />
      </dd>
      <dt>Covers</dt>
      <dd>
        <span className="llmlint-code-text">{rule.files.include.join(", ") || "Every file"}</span>
        {rule.files.exclude.length > 0 ? (
          <>
            {" "}
            except <span className="llmlint-code-text">{rule.files.exclude.join(", ")}</span>
          </>
        ) : null}
      </dd>
      <dt>Judged</dt>
      <dd>
        {rule.relevance === true ? "Always" : rule.relevance === false ? "Never" : `When: ${rule.relevance}`}
        {rule.judges > 1 ? `, by ${counted(rule.judges, "judge")}` : ""}
        {rule.agent === "default" ? "" : `, by the agent ${rule.agent}`}{" "}
        {rule.judges > 1 ? <Hint label="About judges">Each judge answers alone, and the majority decides.</Hint> : null}
      </dd>
      {rule.overrides.length > 0 ? (
        <>
          <dt>Changed here</dt>
          <dd className={overridesClass}>
            <ul className="llmlint-plain-list">
              {rule.overrides.map((override) => (
                <li key={`${override.field} ${override.source.id} ${override.line}`}>
                  <span className="llmlint-code-text">{override.field}</span> by {sourceName(override.source)}{" "}
                  <SourceLink source={override.source} line={override.line} url={override.url} />
                </li>
              ))}
            </ul>
          </dd>
        </>
      ) : null}
    </dl>
  );
}

/** Every repository a rule is used in, in a few words. */
export function repositoriesText(repositories: readonly string[]): string {
  return repositories.length > 3 ? counted(repositories.length, "repository", "repositories") : listed(repositories);
}
