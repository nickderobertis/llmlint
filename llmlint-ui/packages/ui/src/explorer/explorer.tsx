import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { LlmlintDataProvider, useLlmlintRefresh } from "../data/provider.tsx";
import type { LlmlintDataSource } from "../data/types.ts";
import { ALL_RULES, RuleList } from "../rules/rule-list.tsx";
import { ALL_RUNS, RunList } from "../runs/run-list.tsx";
import { wholeNumber } from "../shared/check.ts";
import { When } from "../shared/parts.tsx";
import { cx, type HrefFor, type RenderLink, type Styled, UiSettingsProvider, useUiSettings } from "../shared/ui.tsx";
import { type ExplorerAddress, type ExplorerView, pathOf, type Route, targetPath, useRoute } from "./address.ts";
import { Overview, type OverviewDates } from "./overview.tsx";
import { ConversationPage, RulePage, RunPage, StoragePage } from "./pages.tsx";
import type { RenderConversation, TestParts } from "./parts.ts";

/** The parts of a {@link LlmlintExplorer} a consumer can class. */
export type ExplorerPart = "header" | "nav" | "main" | "heading";

/** The views to offer, at least one of them. */
export type ExplorerViews = readonly [ExplorerView, ...ExplorerView[]];

const ALL: ExplorerViews = ["overview", "rules", "runs", "cases", "storage"];

/** Props of {@link LlmlintExplorer}. */
export interface LlmlintExplorerProps extends Styled<ExplorerPart> {
  /** Where llmlint's history comes from: all the explorer needs. */
  source: LlmlintDataSource;
  /** A companion tool's part, such as `testParts(source)` of `@llmlint/ui/tests`; without it, or
   * where the tool is not there, nothing shows a sign of one. */
  tests?: TestParts;
  /** Draws a judge's conversation, such as with `RunConversation` of `@llmlint/ui/transcript`;
   * without it no conversation is offered. */
  renderConversation?: RenderConversation | undefined;
  /** Where the address of what is shown is kept; the page's hash by default. */
  address?: ExplorerAddress | undefined;
  /** The views to offer; all of them when absent. `cases` is offered only with `tests`. */
  views?: ExplorerViews;
  renderLink?: RenderLink;
}

/**
 * The whole experience over one data source: every repository, rule and run, and the space they
 * take, each view and each thing in it at its own address.
 */
export function LlmlintExplorer({ source, tests, views = ALL, renderLink, ...rest }: LlmlintExplorerProps): ReactNode {
  // A caller in plain JavaScript has no type to refuse these.
  if (views.length === 0) throw new Error("LlmlintExplorer needs at least one view in `views`, or none given for all");
  if (!tests && views.every((view) => view === "cases")) {
    throw new Error("LlmlintExplorer offers `cases` only with `tests`; give it `tests`, or another view");
  }
  // One element for every render, so a list written in place does not make each one new.
  const key = ALL.filter((view) => views.includes(view)).join(" ");
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` names every view in `views`, in the order they are shown
  const wanted = useMemo(() => ALL.filter((view) => views.includes(view)), [key]);
  return (
    <LlmlintDataProvider source={source} {...(renderLink ? { renderLink } : {})}>
      <Addressed tests={tests} wanted={wanted} {...rest} />
    </LlmlintDataProvider>
  );
}

type Shared = Omit<LlmlintExplorerProps, "source" | "views" | "renderLink" | "tests"> & {
  wanted: readonly ExplorerView[];
};

/** Gives the companion tool its data and addresses, which decide what there is to offer. */
function Addressed({ tests, wanted, ...rest }: Shared & { tests: TestParts | undefined }): ReactNode {
  const { address } = rest;
  const { renderLink } = useUiSettings();
  const href = useCallback((path: string) => address?.href(path) ?? `#${path}`, [address]);
  const hrefFor = useCallback<HrefFor>(
    (target) => {
      const path = targetPath(target, wanted);
      return path === undefined ? undefined : href(path);
    },
    [href, wanted],
  );
  const addressOf = useCallback(
    (path: readonly string[], parameters?: Record<string, string>) => href(pathOf(["cases", ...path], parameters)),
    [href],
  );
  if (!tests) return <Shell parts={undefined} presence="absent" wanted={wanted} hrefFor={hrefFor} {...rest} />;
  return (
    <tests.Provider
      addressOf={wanted.includes("cases") ? addressOf : undefined}
      conversations={rest.renderConversation !== undefined}
      hrefFor={hrefFor}
      renderLink={renderLink}
    >
      <WithParts tests={tests} wanted={wanted} hrefFor={hrefFor} {...rest} />
    </tests.Provider>
  );
}

function WithParts({ tests, ...rest }: Shared & { tests: TestParts; hrefFor: HrefFor }): ReactNode {
  const presence = tests.usePresence();
  const refresh = tests.useRefresh();
  return <Shell parts={tests} presence={presence} refreshParts={refresh} {...rest} />;
}

interface ShellProps extends Shared {
  parts: TestParts | undefined;
  presence: ReturnType<TestParts["usePresence"]>;
  refreshParts?: () => Promise<void>;
  hrefFor: HrefFor;
}

const HEADINGS: Record<Exclude<ExplorerView, "cases">, string> = {
  overview: "Overview",
  rules: "Rules",
  runs: "Runs",
  storage: "Storage",
};

/** What there is to offer and which of it the address names, given whether the companion tool is there. */
function useOffer({
  wanted,
  presence,
  address,
  hrefFor,
  renderConversation,
}: Pick<ShellProps, "wanted" | "presence" | "address" | "hrefFor" | "renderConversation">) {
  const offered = useMemo(
    () => wanted.filter((view) => view !== "cases" || presence === "available" || presence === "unreadable"),
    [wanted, presence],
  );
  // Until the tool has answered, its address is neither its view nor another's.
  const routed = useMemo(() => (presence === "waiting" ? wanted : offered), [presence, wanted, offered]);
  const views = useMemo((): ExplorerViews => {
    const [first = "overview", ...others] = routed;
    return [first, ...others];
  }, [routed]);
  const { route, href } = useRoute(address, views);
  const offeredHref = useCallback<HrefFor>(
    (target) => (target.view === "conversation" && !renderConversation ? undefined : hrefFor(target)),
    [hrefFor, renderConversation],
  );
  return { offered, routed, route, href, offeredHref };
}

function Shell({
  parts,
  presence,
  refreshParts,
  wanted,
  hrefFor,
  renderConversation,
  address,
  className,
  classNames,
}: ShellProps): ReactNode {
  const shown = parts && (presence === "available" || presence === "unreadable") ? parts : undefined;
  const { offered, routed, route, href, offeredHref } = useOffer({
    wanted,
    presence,
    address,
    hrefFor,
    renderConversation,
  });
  const outer = useUiSettings();
  if (routed.length === 0) return <p className="llmlint-root">There is nothing to show here.</p>;
  const title = (view: ExplorerView) => (view === "cases" ? (shown?.words.tab ?? "llmlint") : HEADINGS[view]);
  return (
    <div className={cx("llmlint-root llmlint-explorer", className)}>
      <nav className={cx("llmlint-explorer-nav", classNames?.nav)} aria-label="llmlint">
        {offered.map((view) => (
          <span key={view}>
            {outer.renderLink({
              href: href(pathOf([view])),
              children: title(view),
              className: "llmlint-explorer-tab",
              "aria-current": route.view === view ? "page" : undefined,
            })}
          </span>
        ))}
      </nav>
      <main className={cx("llmlint-explorer-main", classNames?.main)}>
        <header className={cx("llmlint-explorer-header", classNames?.header)}>
          <h1 className={classNames?.heading}>{title(route.view)}</h1>
          <Refresh parts={refreshParts} />
        </header>
        <UiSettingsProvider hrefFor={offeredHref}>
          <Page
            route={route}
            parts={presence === "available" ? parts : undefined}
            shown={shown}
            renderConversation={renderConversation}
          />
        </UiSettingsProvider>
      </main>
    </div>
  );
}

/** What a person narrowed each list to, kept while they look at something in it. */
function useNarrowing() {
  const [dates, setDates] = useState<OverviewDates>({ dates: "90", since: undefined });
  const [rules, setRules] = useState(ALL_RULES);
  const [runs, setRuns] = useState(ALL_RUNS);
  return { dates, setDates, rules, setRules, runs, setRuns };
}

/** Starts another page at its top, except where its address names a line, which shows itself. */
function usePageTop(route: Route) {
  const place = useRef<HTMLDivElement>(null);
  const { view, path, parameters } = route;
  const key = path.join("/");
  const toLine = parameters.has("line");
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new page is what scrolls
  useEffect(() => {
    if (!toLine && place.current && place.current.getBoundingClientRect().top < 0) {
      place.current.scrollIntoView({ block: "start" });
    }
  }, [view, key]);
  return place;
}

function Page({
  route,
  parts,
  shown,
  renderConversation,
}: {
  route: Route;
  /** The companion tool's, where it can be asked. */
  parts: TestParts | undefined;
  /** The same, where it can at least say that it cannot be read. */
  shown: TestParts | undefined;
  renderConversation: RenderConversation | undefined;
}): ReactNode {
  const { dates, setDates, rules, setRules, runs, setRuns } = useNarrowing();
  const { view, path, parameters } = route;
  const [id, what, index] = path;
  const conversation = wholeNumber(index, 0);
  const place = usePageTop(route);
  const page = () => {
    switch (view) {
      case "overview":
        return <Overview dates={dates} onDatesChange={setDates} />;
      case "rules":
        return id === undefined ? (
          <RuleList filters={rules} onFiltersChange={setRules} />
        ) : (
          <RulePage key={id} rule={id} parts={parts} />
        );
      case "runs":
        if (id === undefined) return <RunList filters={runs} onFiltersChange={setRuns} />;
        if (what === "conversations" && conversation !== undefined && renderConversation) {
          return (
            <ConversationPage run={id} index={conversation} rule={parameters.get("rule")} render={renderConversation} />
          );
        }
        return <RunPage key={id} run={id} parameters={parameters} />;
      case "cases":
        return shown ? (
          <shown.View address={{ path, parameters }} renderConversation={renderConversation} />
        ) : (
          <p className="llmlint-quiet" role="status">
            Reading…
          </p>
        );
      case "storage":
        return <StoragePage parts={parts} />;
    }
  };
  return <div ref={place}>{page()}</div>;
}

/** Asks everything on screen again, the companion tool’s too, and knows when that last was. */
function useLook(parts: (() => Promise<void>) | undefined) {
  const refresh = useLlmlintRefresh();
  const [looked, setLooked] = useState<string>();
  const [looking, setLooking] = useState(false);
  useEffect(() => setLooked(new Date().toISOString()), []);
  const look = async () => {
    setLooking(true);
    await Promise.all([refresh(), parts?.()]);
    setLooked(new Date().toISOString());
    setLooking(false);
  };
  return { looked, looking, look };
}

/** Asks for what is new when a person wants it, and says when that last was. */
function Refresh({ parts }: { parts: (() => Promise<void>) | undefined }): ReactNode {
  const { looked, looking, look } = useLook(parts);
  return (
    <div className="llmlint-refresh">
      {looked ? (
        <span className="llmlint-quiet">
          Last updated <When at={looked} />
        </span>
      ) : null}
      <button type="button" className="llmlint-button" disabled={looking} onClick={look}>
        {looking ? "Refreshing…" : "Refresh"}
      </button>
    </div>
  );
}
