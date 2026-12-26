import type { ComponentType, ReactNode } from "react";
import type { HistoryConversation, RuleDefinition } from "../data/types.ts";
import type { HrefFor, RenderLink } from "../shared/ui.tsx";

/** A conversation to draw, and the source it came through. */
export interface ConversationProps {
  conversation: HistoryConversation;
  source?: string | undefined;
}

/** Draws a judge's conversation, such as with `RunConversation`. */
export type RenderConversation = (props: ConversationProps) => ReactNode;

/** Where a view of the parts stands: the segments and parameters of its address after its own first. */
export interface PartsAddress {
  path: readonly string[];
  parameters: URLSearchParams;
}

/**
 * What a companion tool adds to the explorer. The explorer knows this shape alone: every word of
 * the tool's own, and all of its code, comes with it.
 */
export interface TestParts {
  /** The words of its tab and of the switch on a rule's page. */
  words: { tab: string; ruleSwitch: string };
  /** Holds the tool's own data for everything below, and where its views open. */
  Provider: ComponentType<{
    children?: ReactNode;
    /** The address of one of its views, by the segments and parameters after its own first. */
    addressOf: ((path: readonly string[], parameters?: Record<string, string>) => string) | undefined;
    /** Whether a conversation can be drawn; without, none is linked to. */
    conversations: boolean;
    hrefFor: HrefFor;
    renderLink?: RenderLink | undefined;
  }>;
  /** Whether the tool is there: asked before anything else, which is shown only once it is `available`. */
  usePresence: () => "waiting" | "available" | "absent" | "unreadable";
  /** Asks everything of its own on screen again. */
  useRefresh: () => () => Promise<void>;
  /** Its own view, which says so itself where the tool is `unreadable`. */
  View: ComponentType<{ address: PartsAddress; renderConversation?: RenderConversation | undefined }>;
  /** What a rule's page shows above its history. */
  RuleExtra: ComponentType<{ rule: RuleDefinition }>;
  /** What a rule's page shows in place of its history while the switch is on. */
  RuleHistory: ComponentType<{ rule: string }>;
  /** Its own part of the storage view. */
  Storage: ComponentType;
}
