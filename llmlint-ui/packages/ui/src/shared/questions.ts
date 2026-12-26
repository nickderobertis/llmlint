import { useCallback, useEffect, useMemo, useRef, useSyncExternalStore } from "react";

/** Whether an answer's links have been made. */
export type LinkState = "ready" | "pending" | "unavailable";
export const LINK_STATES: { readonly [State in LinkState]: true } = { ready: true, pending: true, unavailable: true };

/** What may accompany a question to a data source. */
export interface AskOptions<T = never> {
  /** Aborted once nobody waits for the answer. */
  signal?: AbortSignal;
  /** Given the same answer again when more of it is known, such as links made after its rows. */
  onUpdate?: (answer: T) => void;
  /** Told whether the answer's links have been made. */
  onLinks?: (state: LinkState) => void;
}

/** What a hook answers: the document once read, the error a read gave, and whether it reads. */
export interface Loaded<T> {
  data: T | undefined;
  error: Error | undefined;
  loading: boolean;
  links: LinkState | undefined;
  /** Asks again, such as after an error. */
  retry: () => void;
}

/** Every page read so far, and `more()` to read the next. */
export interface LoadedPages<T> extends Loaded<T> {
  pages: readonly T[];
  hasMore: boolean;
  more: () => void;
}

type Ask<T> = (cursor: string | undefined, options: AskOptions<T>) => Promise<T>;

interface Snapshot {
  pages: readonly unknown[];
  error: Error | undefined;
  loading: boolean;
  links: LinkState | undefined;
}

interface Held {
  snapshot: Snapshot;
  ask: Ask<unknown>;
  views: Set<() => void>;
  controller: AbortController | undefined;
  answeredAt: number;
}

const WAITING: Snapshot = { pages: [], error: undefined, loading: true, links: undefined };
const IDLE: Snapshot = { ...WAITING, loading: false };
/** An answer this new is not asked for again when another view opens on it. */
const FRESH_MS = 5_000;

function nextOf(page: unknown): string | undefined {
  if (typeof page !== "object" || page === null || !("next_cursor" in page)) return undefined;
  return typeof page.next_cursor === "string" ? page.next_cursor : undefined;
}

/**
 * The questions of one data source, each held once by its key and shared by every view asking it.
 * An answer shows at once when a view returns to it, and is asked for again behind that.
 */
export class Questions {
  private readonly held = new Map<string, Held>();

  read(key: string): Snapshot {
    return this.held.get(key)?.snapshot ?? WAITING;
  }

  /** Show `key` to `view` until the answer is called. */
  watch(key: string, ask: Ask<unknown>, view: () => void): () => void {
    let held = this.held.get(key);
    if (!held) {
      held = { snapshot: WAITING, ask, views: new Set(), controller: undefined, answeredAt: 0 };
      this.held.set(key, held);
    }
    const question = held;
    question.ask = ask;
    question.views.add(view);
    const busy = question.controller !== undefined && question.snapshot.loading;
    if (!busy && Date.now() - question.answeredAt > FRESH_MS) this.load(question);
    return () => {
      question.views.delete(view);
      // A view drawn in its place may want the same answer, so it is withdrawn only after that.
      setTimeout(() => {
        if (question.views.size > 0 || !question.controller) return;
        question.controller.abort();
        question.controller = undefined;
        // Whoever returns asks for the links nobody waited for.
        if (question.snapshot.links === "pending") question.answeredAt = 0;
        if (question.snapshot.pages.length === 0) this.held.delete(key);
      }, 0);
    };
  }

  /** Ask again everything on screen, and forget the rest. */
  async refresh(): Promise<void> {
    await Promise.all(
      [...this.held].map(([key, held]) => {
        if (held.views.size > 0) return this.load(held);
        this.held.delete(key);
        return undefined;
      }),
    );
  }

  reload(key: string): void {
    const held = this.held.get(key);
    if (held) this.load(held);
  }

  more(key: string): void {
    const held = this.held.get(key);
    const cursor = held && nextOf(held.snapshot.pages.at(-1));
    if (!held || cursor === undefined || held.snapshot.loading) return;
    this.set(held, { loading: true, error: undefined });
    // The pages before it may still wait for their links, so nothing of theirs is withdrawn.
    held.controller ??= new AbortController();
    const { signal } = held.controller;
    this.page(held, cursor, held.snapshot.pages.length, signal).then(
      (page) => {
        if (!signal.aborted) this.set(held, { pages: [...held.snapshot.pages, page], loading: false });
      },
      (error: unknown) => this.fail(held, error, signal),
    );
  }

  private start(held: Held): AbortController {
    held.controller?.abort();
    held.controller = new AbortController();
    return held.controller;
  }

  /** Read as many pages as are shown, from the first, and show them together. */
  private async load(held: Held): Promise<void> {
    const { signal } = this.start(held);
    this.set(held, { loading: true, error: undefined });
    const wanted = Math.max(1, held.snapshot.pages.length);
    const pages: unknown[] = [];
    try {
      let cursor: string | undefined;
      do {
        pages.push(await this.page(held, cursor, pages.length, signal));
        cursor = nextOf(pages.at(-1));
      } while (cursor !== undefined && pages.length < wanted);
      if (signal.aborted) return;
      held.answeredAt = Date.now();
      this.set(held, { pages, loading: false });
    } catch (error) {
      this.fail(held, error, signal);
    }
  }

  private page(held: Held, cursor: string | undefined, at: number, signal: AbortSignal): Promise<unknown> {
    return held.ask(cursor, {
      signal,
      onUpdate: (answer) => {
        if (signal.aborted) return;
        this.set(held, { pages: held.snapshot.pages.map((page, index) => (index === at ? answer : page)) });
      },
      onLinks: (links) => {
        if (!signal.aborted) this.set(held, { links });
      },
    });
  }

  private fail(held: Held, error: unknown, signal: AbortSignal): void {
    if (signal.aborted) return;
    this.set(held, { loading: false, error: error instanceof Error ? error : new Error(String(error)) });
  }

  private set(held: Held, change: Partial<Snapshot>): void {
    held.snapshot = { ...held.snapshot, ...change };
    for (const view of held.views) view();
  }
}

/**
 * Ask `ask` once per distinct `key`; `undefined` asks nothing. While a new key of the same `group`
 * is answered, the last answer stays, so a filter does not blank its list. Another source's never does.
 */
export function useQuestion<T>(
  questions: Questions,
  group: string,
  key: string | undefined,
  ask: Ask<T>,
): LoadedPages<T> {
  const asking = useRef(ask);
  asking.current = ask;
  const subscribe = useCallback(
    (view: () => void) =>
      key === undefined
        ? () => undefined
        : // Only pages this same `ask` gave are read back under its key.
          questions.watch(key, (cursor, options) => asking.current(cursor, options), view),
    [questions, key],
  );
  const read = () => (key === undefined ? IDLE : questions.read(key));
  const snapshot = useSyncExternalStore(subscribe, read, () => (key === undefined ? IDLE : WAITING));
  const last = useRef<{ questions: Questions; group: string; pages: readonly unknown[] }>(undefined);
  useEffect(() => {
    if (snapshot.pages.length > 0) last.current = { questions, group, pages: snapshot.pages };
  });
  const kept =
    snapshot.loading &&
    snapshot.pages.length === 0 &&
    last.current?.questions === questions &&
    last.current.group === group
      ? last.current.pages
      : snapshot.pages;
  return useMemo(() => {
    // A key's answers are all its own `ask`'s, and a group's questions share one document type.
    const pages = kept as readonly T[];
    return {
      pages,
      data: pages[0],
      error: snapshot.error,
      loading: snapshot.loading,
      links: snapshot.links,
      hasMore: nextOf(pages.at(-1)) !== undefined,
      more: () => key !== undefined && questions.more(key),
      retry: () => key !== undefined && questions.reload(key),
    };
  }, [kept, snapshot, questions, key]);
}

/** A person returning asks again, though not within this long of the last look. */
const RETURN_MS = 10_000;

/**
 * Ask `questions` again when a person comes back to the page; never on a timer. No browser journey
 * covers it: a headless Chromium raises neither event when its page is left or returned to, and a
 * browser with a screen is more than this is worth in the gate. test/recovery.test.tsx raises both
 * over the real components, in each of the cases below.
 */
export function useRefreshOnReturn(questions: Questions, enabled: boolean): void {
  useEffect(() => {
    if (!enabled) return;
    let last = Date.now();
    const onReturn = () => {
      if (document.visibilityState === "hidden" || Date.now() - last < RETURN_MS) return;
      last = Date.now();
      questions.refresh();
    };
    document.addEventListener("visibilitychange", onReturn);
    window.addEventListener("focus", onReturn);
    return () => {
      document.removeEventListener("visibilitychange", onReturn);
      window.removeEventListener("focus", onReturn);
    };
  }, [questions, enabled]);
}

/** Reads on until `enough` of a list is there or it ends, and stops at a page that is lost until a
 * person asks again. */
export function usePagesUntil(enough: boolean, { hasMore, loading, error, more }: LoadedPages<unknown>): void {
  useEffect(() => {
    if (!enough && hasMore && !loading && !error) more();
  }, [enough, hasMore, loading, error, more]);
}

/** Reads on to the last page of a list that is wanted whole. */
export function useEveryPage(list: LoadedPages<unknown>): void {
  usePagesUntil(false, list);
}
