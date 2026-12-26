import { createContext, type ReactNode, useCallback, useContext, useMemo } from "react";
import { type AskOptions, type LoadedPages, Questions, useQuestion, useRefreshOnReturn } from "./questions.ts";

/** What a component given its own document asks: nothing. */
const NOTHING = new Questions();

/**
 * The context one tool's data source is held in, and the hooks over it. `missing` says what to
 * wrap a view in where it asks and no source is held.
 */
export function createSourceContext<S extends object>(missing: string) {
  const Context = createContext<{ source: S; questions: Questions } | undefined>(undefined);

  function Provider({
    source,
    autoRefresh,
    children,
  }: {
    source: S;
    autoRefresh: boolean;
    children?: ReactNode;
  }): ReactNode {
    const held = useMemo(() => ({ source, questions: new Questions() }), [source]);
    useRefreshOnReturn(held.questions, autoRefresh);
    return <Context.Provider value={held}>{children}</Context.Provider>;
  }

  function useSource(): S {
    const held = useContext(Context);
    if (!held) throw new Error(missing);
    return held.source;
  }

  /** The source, where one is held. */
  function useOptionalSource(): S | undefined {
    return useContext(Context)?.source;
  }

  function useRefresh(): () => Promise<void> {
    const held = useContext(Context);
    return useCallback(async () => held?.questions.refresh(), [held]);
  }

  /** Ask one question. `undefined` asks nothing; questions of one `group` keep the last answer
   * shown until the next is there. */
  function useAsked<Q extends object, T>(
    kind: string,
    query: Q | undefined,
    ask: (source: S, query: Q, options: AskOptions<T>) => Promise<T>,
    group = kind,
  ): LoadedPages<T> {
    const held = useContext(Context);
    if (query !== undefined && !held) throw new Error(missing);
    return useQuestion<T>(
      held?.questions ?? NOTHING,
      group,
      query && `${kind} ${JSON.stringify(query)}`,
      (cursor, options) => {
        // Only a key asks, and a key needs both.
        if (!held || !query) return Promise.reject(new Error(missing));
        return ask(held.source, cursor === undefined ? query : { ...query, cursor }, options);
      },
    );
  }

  return { Provider, useSource, useOptionalSource, useRefresh, useAsked };
}
