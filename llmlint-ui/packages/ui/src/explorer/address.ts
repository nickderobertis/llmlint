import { useCallback, useMemo, useSyncExternalStore } from "react";
import type { Target } from "../shared/ui.tsx";

/** A view the explorer offers. */
export type ExplorerView = "overview" | "rules" | "runs" | "cases" | "storage";

/**
 * Where the explorer keeps the address of what it shows: the page's hash unless a product gives
 * its own, such as over its router.
 */
export interface ExplorerAddress {
  /** The explorer's own part of the address now, such as `/rules`; empty for its first view. */
  read: () => string;
  /** Call `changed` whenever that changes, until the answer is called. */
  subscribe: (changed: () => void) => () => void;
  /** The whole address that leads to one of the explorer's own, for a link. */
  href: (path: string) => string;
}

const HASH: ExplorerAddress = {
  read: () => (typeof window === "undefined" ? "" : window.location.hash.slice(1)),
  subscribe: (changed) => {
    window.addEventListener("hashchange", changed);
    return () => window.removeEventListener("hashchange", changed);
  },
  href: (path) => `#${path}`,
};

/** An address taken apart: its first segment is the view. */
export interface Route {
  view: ExplorerView;
  path: readonly string[];
  parameters: URLSearchParams;
}

const isView = (name: string | undefined, offered: readonly ExplorerView[]): name is ExplorerView =>
  offered.some((view) => view === name);

/** The route of `address` among the views offered; the first of them for any other. */
export function routeOf(address: string, offered: readonly [ExplorerView, ...ExplorerView[]]): Route {
  const [path = "", query] = address.split("?", 2);
  let segments: string[];
  try {
    segments = path.split("/").filter(Boolean).map(decodeURIComponent);
  } catch {
    segments = [];
  }
  const [view, ...rest] = segments;
  if (!isView(view, offered)) return { view: offered[0], path: [], parameters: new URLSearchParams() };
  return { view, path: rest, parameters: new URLSearchParams(query) };
}

/** The address of a view of the explorer's, by its segments and parameters. */
export function pathOf(segments: readonly string[], parameters: Record<string, string> = {}): string {
  const query = new URLSearchParams(parameters).toString();
  return `/${segments.map(encodeURIComponent).join("/")}${query && `?${query}`}`;
}

/** The address of something of llmlint's; `undefined` where its view is not offered. */
export function targetPath(target: Target, offered: readonly ExplorerView[]): string | undefined {
  switch (target.view) {
    case "rules":
      return isView("rules", offered) ? pathOf(["rules"]) : undefined;
    case "rule":
      return isView("rules", offered) ? pathOf(["rules", target.rule]) : undefined;
    case "runs":
      return isView("runs", offered) ? pathOf(["runs"]) : undefined;
    case "run": {
      const { at, part } = target;
      const parameters = {
        ...(at ? { file: at.path, line: String(at.line) } : {}),
        ...(part ? { part } : {}),
      };
      return isView("runs", offered) ? pathOf(["runs", target.run], parameters) : undefined;
    }
    case "conversation": {
      const { run, index, rule } = target;
      return isView("runs", offered)
        ? pathOf(["runs", run, "conversations", String(index)], rule === undefined ? {} : { rule })
        : undefined;
    }
  }
}

/** The route shown now, and the address of any other. */
export function useRoute(address: ExplorerAddress = HASH, offered: readonly [ExplorerView, ...ExplorerView[]]) {
  const now = useSyncExternalStore(address.subscribe, address.read, () => "");
  const route = useMemo(() => routeOf(now, offered), [now, offered]);
  const href = useCallback((path: string) => address.href(path), [address]);
  return { route, href };
}
