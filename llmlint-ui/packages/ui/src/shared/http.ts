import type { AskOptions, LinkState } from "./questions.ts";

/** What a source asks a server with: `fetch`, or anything answering as it does. */
export type Fetch = (input: string, init?: RequestInit) => Promise<Response>;

/** Options of an HTTP data source. */
export interface HttpSourceOptions {
  /** Where the server's routes are, such as `/api` or `https://llmlint.example.com/api`. */
  baseUrl: string;
  /** The `fetch` to ask with; the global one when absent. */
  fetch?: Fetch;
}

/** A question a source could not answer, in the server's own words where it gave some. */
export class SourceError extends Error {
  override readonly name = "SourceError";
  readonly status: number | undefined;
  readonly code: string | undefined;
  constructor(message: string, about: { status?: number; code?: string } = {}) {
    super(message);
    this.status = about.status;
    this.code = about.code;
  }
}

/** Query parameters by name; a list repeats its name. */
type Parameters = { readonly [name: string]: string | number | readonly string[] | undefined };

/** The version of every document this library reads. */
const SCHEMA_VERSION = 1;
const ASK_AGAIN_MS = 1_000;
const ASK_AGAIN_FOR_MS = 5_000;

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function encode(parameters: Parameters): string {
  const search = new URLSearchParams();
  for (const [name, value] of Object.entries(parameters)) {
    if (value === undefined || value === "") continue;
    for (const item of Array.isArray(value) ? value : [value]) search.append(name, String(item));
  }
  const text = search.toString();
  return text && `?${text}`;
}

function linkState(response: Response): LinkState | undefined {
  const state = response.headers.get("Llmlint-Links");
  return state === "ready" || state === "pending" || state === "unavailable" ? state : undefined;
}

const wait = (ms: number, signal: AbortSignal | undefined) =>
  new Promise<void>((done) => {
    const timer = setTimeout(done, ms);
    signal?.addEventListener("abort", () => {
      clearTimeout(timer);
      done();
    });
  });

/** What a document of a route must hold, beside its schema version, to be read as one. */
type Shape = readonly string[];

/** Asks one server's routes and holds every answer to its document's shape. */
export function createClient({ baseUrl, fetch }: HttpSourceOptions) {
  const base = baseUrl.replace(/\/+$/, "");
  const ask: Fetch = fetch ?? ((input, init) => globalThis.fetch(input, init));

  async function send(route: string, query: string, init: RequestInit) {
    const at = `${base}${route}`;
    let response: Response;
    let text: string;
    try {
      response = await ask(`${at}${query}`, init);
      text = await response.text();
    } catch (error) {
      throw new SourceError(`Could not reach ${at}: ${error instanceof Error ? error.message : String(error)}`);
    }
    const { status } = response;
    let body: unknown;
    try {
      body = JSON.parse(text);
    } catch {
      throw new SourceError(`${at} answered ${status} with no JSON`, { status });
    }
    if (!response.ok) {
      const error = isRecord(body) && isRecord(body.error) ? body.error : {};
      throw new SourceError(typeof error.message === "string" ? error.message : `${at} answered ${status}`, {
        status,
        ...(typeof error.code === "string" ? { code: error.code } : {}),
      });
    }
    return { at, body, response };
  }

  /** `body` as the route's document, by its version and the members named. */
  function document<T>(at: string, body: unknown, shape: Shape): T {
    if (!isRecord(body) || shape.some((member) => !(member in body)))
      throw new SourceError(`${at} answered a document of another shape`);
    if (body.schema_version !== SCHEMA_VERSION)
      throw new SourceError(
        `${at} answered a document of version ${String(body.schema_version)}, and this page reads version ${SCHEMA_VERSION}`,
      );
    // Its version and members are the route's document's.
    return body as T;
  }

  return {
    /** The document `route` answers. While its links are pending it is asked for again after a
     * second, up to five in all, and each answer given to `onUpdate`. */
    async get<T>(route: string, parameters: Parameters, shape: Shape, options: AskOptions<T> = {}): Promise<T> {
      const { signal, onUpdate, onLinks } = options;
      const query = encode(parameters);
      const read = async () => {
        const { at, body, response } = await send(route, query, { method: "GET", ...(signal ? { signal } : {}) });
        const links = linkState(response);
        if (links) onLinks?.(links);
        return { answer: document<T>(at, body, shape), links };
      };
      const first = await read();
      if (first.links === "pending" && onUpdate) {
        void (async () => {
          for (let waited = ASK_AGAIN_MS; waited <= ASK_AGAIN_FOR_MS; waited += ASK_AGAIN_MS) {
            await wait(ASK_AGAIN_MS, signal);
            if (signal?.aborted) return;
            const next = await read();
            if (signal?.aborted) return;
            onUpdate(next.answer);
            if (next.links !== "pending") return;
          }
          // The rows are already shown whole; links that could not be asked for stay text.
        })().catch(() => undefined);
      }
      return first.answer;
    },

    /** What `route` answers that is no versioned document. */
    async state(route: string, options: { signal?: AbortSignal } = {}): Promise<Record<string, unknown>> {
      const { at, body } = await send(route, "", {
        method: "GET",
        ...(options.signal ? { signal: options.signal } : {}),
      });
      if (!isRecord(body) || typeof body.state !== "string") throw new SourceError(`${at} answered no state`);
      return body;
    },

    async post<T>(route: string, request: object, shape: Shape): Promise<T> {
      const { at, body } = await send(route, "", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(request),
      });
      return document<T>(at, body, shape);
    },
  };
}
