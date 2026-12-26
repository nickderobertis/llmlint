import { type ReactNode, useMemo, useState } from "react";
import {
  useConversation,
  useLlmlintRefresh,
  useOverview,
  usePrune,
  useRuleHistory,
  useRules,
  useRun,
  useUsage,
} from "../data/provider.tsx";
import { RuleHistory } from "../history/rule-history.tsx";
import { RuleVersions } from "../history/versions.tsx";
import { RuleFacts } from "../rules/card.tsx";
import { pathIn } from "../runs/diff-view.tsx";
import { OutcomeBar } from "../runs/outcome-bar.tsx";
import { OutcomeList } from "../runs/outcome-list.tsx";
import { RunView } from "../runs/run-view.tsx";
import { wholeNumber } from "../shared/check.ts";
import { formatBytes } from "../shared/format.ts";
import { failedText } from "../shared/outcomes.tsx";
import { Answered, Asked, RepositoryName, When } from "../shared/parts.tsx";
import { StoragePanel } from "../shared/storage.tsx";
import { OwnLink } from "../shared/ui.tsx";
import type { RenderConversation, TestParts } from "./parts.ts";

/** A rule as last seen and its wordings, and the question to speak of while neither is known. */
function useRule(rule: string) {
  const known = useRules({ rule, limit: 1 });
  // The rule's own definition comes with its history too, which has it where the list does not.
  const history = useRuleHistory({ id: rule });
  const definition = known.data?.rows[0]?.definition ?? history.data?.definition;
  const asked = known.error && !history.error ? known : history;
  const versions = history.data?.versions ?? [];
  // The history says below that it is itself stale.
  const stale = known.data && known.error ? known : undefined;
  return { definition, versions, asked, stale };
}

/** One rule: its text and source, its tests where a companion tool shows some, and its history. */
export function RulePage({ rule, parts }: { rule: string; parts: TestParts | undefined }): ReactNode {
  const [switched, setSwitched] = useState(false);
  const { definition, versions, asked, stale } = useRule(rule);
  if (!definition) return <Asked asked={asked} what="the rule" />;
  return (
    <div className="llmlint-view llmlint-rule-page">
      <section className="llmlint-card" aria-label="The rule">
        {stale ? <Asked asked={stale} what="the rule" /> : null}
        <h2 className="llmlint-code-text llmlint-rule-name">{definition.name}</h2>
        <p className="llmlint-rule-description">{definition.description}</p>
        <RuleFacts rule={definition} />
        {versions.length > 1 ? (
          <details>
            <summary>{versions.length} wordings</summary>
            <RuleVersions versions={versions} />
          </details>
        ) : null}
      </section>
      {parts ? (
        <>
          <parts.RuleExtra rule={definition} />
          <label className="llmlint-rule-switch">
            <input type="checkbox" checked={switched} onChange={(event) => setSwitched(event.target.checked)} />{" "}
            {parts.words.ruleSwitch}
          </label>
        </>
      ) : null}
      {parts && switched ? <parts.RuleHistory rule={definition.id} /> : <RuleHistory rule={definition.id} />}
    </div>
  );
}

/** One run in full. */
export function RunPage({ run, parameters }: { run: string; parameters: URLSearchParams }): ReactNode {
  const file = parameters.get("file");
  const line = wholeNumber(parameters.get("line"), 1);
  const focus = useMemo(() => (file && line ? { path: file, line } : undefined), [file, line]);
  const overview = useOverview({});
  return <RunView id={run} focus={focus} discovery={overview.data?.discovery} />;
}

/** A run and what one of its conversations judged, the verdict a person came from first. */
function useVerdicts(run: string, index: number, rule: string | null) {
  const about = useRun(run);
  const { data } = about;
  const judged = data?.conversations[index]?.rules ?? [];
  const outcomes = data?.outcomes.filter((each) => judged.includes(each.rule_id)) ?? [];
  const ordered = [
    ...outcomes.filter((each) => each.rule_id === rule),
    ...outcomes.filter((each) => each.rule_id !== rule),
  ];
  return { about, ordered };
}

/** A judge's conversation beside the verdicts it explains, each line they name leading back to the diff. */
export function ConversationPage({
  run,
  index,
  rule,
  render,
}: {
  run: string;
  index: number;
  rule: string | null;
  render: RenderConversation;
}): ReactNode {
  const asked = useConversation({ run, index });
  const { about, ordered } = useVerdicts(run, index, rule);
  return (
    <div className="llmlint-view llmlint-conversation-page">
      <div>
        <p>
          <OwnLink to={{ view: "run", run }}>← The run</OwnLink>
        </p>
        <Answered asked={about} what="the run">
          {(data) => (
            <>
              <p className="llmlint-run-heading">
                <strong>
                  <RepositoryName repository={data.repository} />
                </strong>
                <When at={data.timestamp} />
              </p>
              <section className="llmlint-card" aria-label="Result">
                <p className="llmlint-result">
                  <strong>{failedText(data.counts)}</strong>
                </p>
                <OutcomeBar counts={data.counts} />
              </section>
              <section className="llmlint-card" aria-label="Verdicts of this conversation">
                <OutcomeList
                  run={run}
                  outcomes={ordered}
                  ruleSet={data.rule_set}
                  conversations={data.conversations}
                  hasPlace={({ path }) => data.diff?.files.some((each) => each.path === pathIn(data, path)) ?? false}
                  marked={rule === null ? undefined : { rules: [rule], label: "Opened from here" }}
                />
              </section>
            </>
          )}
        </Answered>
      </div>
      <section className="llmlint-card" aria-label="Conversation">
        <Answered asked={asked} what="the conversation">
          {(conversation) => render({ conversation, source: about.data?.discovered_by })}
        </Answered>
      </section>
    </div>
  );
}

/** The space llmlint's history takes and its removal, beside a companion tool's own. */
export function StoragePage({ parts }: { parts: TestParts | undefined }): ReactNode {
  const usage = useUsage();
  const prune = usePrune();
  const refresh = useLlmlintRefresh();
  return (
    <div className="llmlint-view llmlint-storage-page">
      <div>
        <Answered asked={usage} what="llmlint’s storage">
          {(data) => (
            <StoragePanel
              tool="llmlint"
              noun="run"
              loses="Their results and diffs cannot be brought back. Conversations stay in oneharness."
              facts={{ ...data, part: `${formatBytes(data.diff_bytes)} of it diffs` }}
              remove={prune}
              onRemoved={refresh}
            />
          )}
        </Answered>
      </div>
      {parts ? (
        <div>
          <parts.Storage />
        </div>
      ) : null}
    </div>
  );
}
