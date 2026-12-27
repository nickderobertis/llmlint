import "./oneharness.css";
import type { ConversationProps } from "@llmlint/ui/explorer";
import { RunConversation } from "@llmlint/ui/transcript";

/** A judge's conversation, with the stylesheet its turns are drawn by. */
export default function Transcript(props: ConversationProps) {
  return <RunConversation {...props} />;
}
