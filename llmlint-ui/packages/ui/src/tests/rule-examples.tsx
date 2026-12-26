import { Fragment, type ReactNode, useMemo } from "react";
import { useRuleSet } from "../data/provider.tsx";
import type { RuleDefinition } from "../data/types.ts";
import { type DiffMark, excerpt, globMatcher } from "../diff/marks.ts";
import { type DiffLine, parsePatch } from "../diff/parse.ts";
import { PatchExcerpt } from "../diff/patch.tsx";
import { cx, type Styled } from "../shared/ui.tsx";
import { useHeldExamples } from "./provider.tsx";
import { RuleCases } from "./rule-cases.tsx";
import type { Example, RuleExamplesDocument } from "./types.ts";

/** The parts of a {@link RuleExamples} a consumer can class. */
export type RuleExamplesPart = "example" | "verdict" | "lines" | "rationale";

/** The lines of one file an example shows first, cut from its patch. */
export interface ExampleLines {
  path: string;
  lines: readonly DiffLine[];
}

/** An example ready to draw: as its document has it, with its lines already cut from the patch. */
export interface ShownExample extends Example {
  /** The lines its places name with two around them, or the first change in a file its rule covers. */
  lines: readonly ExampleLines[];
}

/** Props of {@link RuleExamples}. */
export interface RuleExamplesProps extends Styled<RuleExamplesPart> {
  /** The rule's id. */
  rule: string;
  /** The examples; those the provider's source holds when absent. */
  examples?: RuleExamplesDocument;
  /** The files the rule covers, for an example that names no place; read from the provider's rule
   * set when absent. */
  files?: RuleDefinition["files"];
  /** Draws an example in the product's own way. */
  renderExample?: (example: ShownExample) => ReactNode;
}

/** A rule’s examples ready to draw, `undefined` where no document holds any, and the files the rule covers. */
function useShownExamples({ rule, examples, files }: RuleExamplesProps) {
  const held = useHeldExamples();
  const ruleSet = useRuleSet();
  const covers = files ?? ruleSet?.rules.find((each) => each.id === rule)?.files;
  const document = examples ?? held;
  const shown = useMemo(() => {
    const covered = globMatcher(covers);
    return document?.examples
      .filter((example) => example.rule_id === rule)
      .map((example) => {
        const marks = marksOf(example);
        const lines = excerpt(parsePatch(example.patch), marks, covered).map((file) => ({
          path: file.path,
          lines: file.hunks.flatMap((hunk) => hunk.lines),
        }));
        return { example: { ...example, lines }, marks, covered };
      });
  }, [document, rule, covers]);
  return { shown, covers };
}

/**
 * A rule's passing and failing examples: the lines that matter and why. Over a source with a
 * history rather than examples, they are the rule's test cases.
 */
export function RuleExamples({
  rule,
  examples,
  files,
  renderExample,
  className,
  classNames,
}: RuleExamplesProps): ReactNode {
  const { shown, covers } = useShownExamples({ rule, ...(examples ? { examples } : {}), ...(files ? { files } : {}) });
  if (!shown) return <RuleCases rule={rule} {...(covers ? { files: covers } : {})} className={className} />;
  if (shown.length === 0) return <p className="llmlint-quiet">No examples</p>;
  return (
    <div className={cx("llmlint-view llmlint-examples", className)}>
      {shown.map(({ example, marks, covered }) => (
        <Fragment key={`${example.repository} ${example.case}`}>
          {renderExample ? (
            renderExample(example)
          ) : (
            <figure className={cx("llmlint-example", classNames?.example)} data-verdict={example.verdict}>
              <figcaption className={cx("llmlint-eyebrow", classNames?.verdict)}>
                {example.verdict === "pass" ? "Passes" : "Fails"}
              </figcaption>
              <PatchExcerpt patch={example.patch} marks={marks} covered={covered} className={classNames?.lines} />
              {example.rationales.map((rationale) => (
                <p key={rationale} className={classNames?.rationale}>
                  {rationale}
                </p>
              ))}
            </figure>
          )}
        </Fragment>
      ))}
    </div>
  );
}

function marksOf({ at, verdict }: Example): DiffMark[] {
  return at.map(({ path, side, start, end }) => ({
    path,
    side,
    start,
    end,
    tone: verdict,
    title: verdict === "pass" ? "The rule passes on this" : "The rule fails here",
  }));
}
