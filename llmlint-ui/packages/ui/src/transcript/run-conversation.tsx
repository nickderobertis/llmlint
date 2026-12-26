import { ConversationTimeline, conversationFromHistory, type HistoryRecordLike, TurnCard } from "@oneharness/ui";
import { type ReactNode, useMemo, useState } from "react";
import { useConversation } from "../data/provider.tsx";
import type { HistoryConversation } from "../data/types.ts";
import { nameInId } from "../runs/outcome-list.tsx";
import { isRecord } from "../shared/check.ts";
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

/** What `conversationFromHistory` reads of every record, each a text. */
const TURN_TEXTS = ["harness", "name", "project", "prompt", "session", "status", "timestamp"];

/** Whether a record holds what a turn is drawn from; one still being written does not. */
function isTurn(record: unknown): record is HistoryRecordLike {
  return (
    isRecord(record) &&
    record.type !== "incomplete" &&
    TURN_TEXTS.every((name) => typeof record[name] === "string") &&
    isRecord(record.usage) &&
    (record.events === undefined || record.events === null || Array.isArray(record.events))
  );
}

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
