import "@llmlint/ui/styles.css";
import "./page.css";
import { createHttpSource } from "@llmlint/ui/data";
import { type ConversationProps, LlmlintExplorer } from "@llmlint/ui/explorer";
import { createHttpTestSource, testParts } from "@llmlint/ui/tests";
import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";

const API = { baseUrl: "/api" };
const source = createHttpSource(API);
const tests = testParts(createHttpTestSource(API));

// Most of the page's code is what draws a transcript, so it comes with the first one.
const Transcript = lazy(() => import("./transcript.tsx"));

const conversation = (props: ConversationProps) => (
  <Suspense
    fallback={
      <p className="llmlint-quiet" role="status">
        Reading…
      </p>
    }
  >
    <Transcript {...props} />
  </Suspense>
);

const place = document.getElementById("page");
if (!place) throw new Error("index.html holds the place this page is drawn in");
createRoot(place).render(
  <StrictMode>
    <LlmlintExplorer source={source} tests={tests} renderConversation={conversation} />
  </StrictMode>,
);
