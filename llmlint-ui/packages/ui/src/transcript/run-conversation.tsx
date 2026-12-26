import { ConversationTimeline, conversationFromHistory, type HistoryRecordLike, TurnCard } from "@oneharness/ui";
import { type ReactNode, useMemo, useState } from "react";
import { useConversation } from "../data/provider.tsx";
import type { HistoryConversation } from "../data/types.ts";
import { nameInId } from "../runs/outcome-list.tsx";
import { checkOf, type Schema, schemaOf } from "../shared/check.ts";
import { counted, NOT_RECORDED } from "../shared/format.ts";
import { Asked, ConversationNotRecorded } from "../shared/parts.tsx";
import { cx, type Styled } from "../shared/ui.tsx";
import { unavailableText } from "../shared/unavailable.ts";

/** Props of {@link RunConversation}. */
export interface RunConversationProps extends Styled<"heading" | "transcript"> {
  /** The conversation; asked of the provider's source by `run` and `index` when absent. */
  conversation?: HistoryConversation;
  /** The run's id. */
  run?: string;
  /** Which of the run's conversations, from 0. */
  index?: number;
  /** The source the run came through, named where its conversation cannot be reached. */
  source?: string | undefined;
}

/** A judge's conversation: what it was asked, what it looked at and what it answered. */
export function RunConversation({ conversation, run, index = 0, source, className, classNames }: RunConversationProps) {
  const asked = useConversation(conversation || run === undefined ? undefined : { run, index });
  const shown = conversation ?? asked.data;
  if (!shown) return <Asked asked={asked} what="the conversation" />;
  const { harness, model, rules, state } = shown.conversation;
  return (
    <section className={cx("llmlint-view llmlint-conversation", className)} aria-label="Conversation">
      <p className={classNames?.heading}>
        <strong>{harness ?? "Judge"}</strong> <span className="llmlint-pill">{model ?? `Model: ${NOT_RECORDED}`}</span>{" "}
        <span className="llmlint-quiet">
          judged {counted(rules.length, "rule")}: {rules.map(nameInId).join(", ")}
        </span>
      </p>
      {shown.records && shown.records.length > 0 ? (
        <div className={classNames?.transcript}>
          <Transcript records={shown.records} />
        </div>
      ) : state === "not-recorded" ? (
        <p>
          <ConversationNotRecorded />
        </p>
      ) : (
        <p>{unavailableText(shown.unavailable ?? "missing", "conversation", source)}</p>
      )}
    </section>
  );
}

type HistoryEvent = NonNullable<HistoryRecordLike["events"]>[number];

const TEXT: Schema = { type: "string" };
const MAYBE_TEXT: Schema = { type: ["string", "null"] };
const MAYBE_NUMBER: Schema = { type: ["number", "null"] };

const EVENT = schemaOf<HistoryEvent>(
  { index: { type: "integer" }, input: {}, kind: TEXT, name: MAYBE_TEXT, output: MAYBE_TEXT },
  ["input", "name", "output"],
);

const TOKENS = {
  cache_read_tokens: MAYBE_NUMBER,
  cache_write_tokens: MAYBE_NUMBER,
  cost_usd: MAYBE_NUMBER,
  input_tokens: MAYBE_NUMBER,
  output_tokens: MAYBE_NUMBER,
};

const LABELS: Schema = { type: ["object", "null"], patternProperties: { "": TEXT } };

/** What @oneharness/ui draws a turn from: it checks nothing itself, and leaves that to whoever has the records. */
const recordCheck = checkOf<HistoryRecordLike>(
  schemaOf<HistoryRecordLike>(
    {
      duration_ms: MAYBE_NUMBER,
      events: { type: ["array", "null"], items: EVENT },
      failure_kind: MAYBE_TEXT,
      finished_at: MAYBE_TEXT,
      harness: TEXT,
      labels: LABELS,
      model: MAYBE_TEXT,
      model_ms: MAYBE_NUMBER,
      name: TEXT,
      project: TEXT,
      prompt: TEXT,
      session: TEXT,
      session_id: MAYBE_TEXT,
      started_at: MAYBE_TEXT,
      status: TEXT,
      text: MAYBE_TEXT,
      time_to_first_token_ms: MAYBE_NUMBER,
      timestamp: TEXT,
      tool_ms: MAYBE_NUMBER,
      usage: schemaOf<HistoryRecordLike["usage"]>(TOKENS, [
        "cache_read_tokens",
        "cache_write_tokens",
        "cost_usd",
        "input_tokens",
        "output_tokens",
      ]),
    },
    [
      "duration_ms",
      "events",
      "failure_kind",
      "finished_at",
      "labels",
      "model",
      "model_ms",
      "session_id",
      "started_at",
      "text",
      "time_to_first_token_ms",
      "tool_ms",
    ],
  ),
);

/** Whether a record holds what a turn is drawn from; one still being written does not. */
const isTurn = (record: unknown): record is HistoryRecordLike => recordCheck(record, "") === undefined;

/** The turns of a session’s records, `undefined` where none can be drawn, and the one a person chose. */
function useTurns(records: readonly unknown[]) {
  const [turn, setTurn] = useState<string>();
  const turns = useMemo(() => {
    const read = records.filter(isTurn);
    return read.length > 0 ? conversationFromHistory(read).turns : undefined;
  }, [records]);
  return { turns, turn, setTurn };
}

function Transcript({ records }: { records: readonly unknown[] }): ReactNode {
  const { turns, turn, setTurn } = useTurns(records);
  if (!turns) return <p>The conversation’s records cannot be read.</p>;
  return (
    <>
      <ConversationTimeline turns={turns} onSelectTurn={setTurn} {...(turn ? { focus: { turnId: turn } } : {})} />
      {turns.map((each) => (
        <TurnCard key={each.id} turn={each} {...(turn === each.id ? { focus: { turnId: turn } } : {})} />
      ))}
    </>
  );
}
