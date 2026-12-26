// The whole explorer over the served history, with what the query leaves in.
import "./oneharness.css";
import "@llmlint/ui/styles.css";
import "./page.css";
import { createHttpSource } from "@llmlint/ui/data";
import {
  type ConversationProps,
  type ExplorerAddress,
  type ExplorerView,
  type ExplorerViews,
  LlmlintExplorer,
} from "@llmlint/ui/explorer";
import { createHttpTestSource, testParts } from "@llmlint/ui/tests";
import { RunConversation } from "@llmlint/ui/transcript";
import { Component, type ReactNode } from "react";
import { query, show } from "./page.ts";

/** `given`, or the same source by one who offers no removal through it. */
function offered<S extends { prune?: unknown }>(given: S): S {
  if (query.has("no-removal")) delete given.prune;
  return given;
}

const source = offered(createHttpSource({ baseUrl: "/api" }));
const tests = query.has("no-tests") ? undefined : testParts(offered(createHttpTestSource({ baseUrl: "/api" })));
// The journey names views, an empty list among them, as a caller with no types could.
const views = query.get("views")?.split(",").filter(Boolean) as ExplorerView[] | undefined;

/** The address as a product that owns the page's hash might keep it: in a parameter of its own. */
const own: ExplorerAddress = {
  read: () => new URLSearchParams(window.location.search).get("at") ?? "",
  subscribe: (changed) => {
    window.addEventListener("popstate", changed);
    return () => window.removeEventListener("popstate", changed);
  },
  href: (path) => `?${new URLSearchParams({ "own-address": "", at: path })}`,
};

/** Shows the words an explorer was refused with. */
class Refused extends Component<{ children: ReactNode }, { words?: string }> {
  override state: { words?: string } = {};
  static getDerivedStateFromError(error: unknown) {
    return { words: String(error) };
  }
  override render() {
    return this.state.words ? <p role="alert">{this.state.words}</p> : this.props.children;
  }
}

show(
  <Refused>
    <LlmlintExplorer
      source={source}
      {...(tests ? { tests } : {})}
      {...(query.has("own-address") ? { address: own } : {})}
      {...(views ? { views: views as unknown as ExplorerViews } : {})}
      {...(query.has("no-conversations")
        ? {}
        : { renderConversation: (props: ConversationProps) => <RunConversation {...props} /> })}
    />
  </Refused>,
);
