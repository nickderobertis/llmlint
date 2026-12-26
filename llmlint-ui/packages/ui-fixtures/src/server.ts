import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { llmlintAnswer, prune, Refusal, testAnswer } from "./answers.ts";
import type { FixtureHistory } from "./history.ts";

/** A request a server was asked. */
export interface Asked {
  method: string;
  /** The route after the API's own path, with its query. */
  path: string;
  body: unknown;
}

/** What a request is answered with. */
export interface Answered {
  status: number;
  headers: Record<string, string>;
  body: string;
}

/** `document` with no address in it, as answers are before their links are made. */
function withoutLinks(document: unknown): unknown {
  if (Array.isArray(document)) return document.map(withoutLinks);
  if (typeof document !== "object" || document === null) return document;
  return Object.fromEntries(
    Object.entries(document).map(([key, value]) => [key, /(^|_)url$/.test(key) ? null : withoutLinks(value)]),
  );
}

/**
 * Answers the llmlint-ui server's routes over a made-up history, and only those: another route, a
 * filter one does not take or a method it does not answer is refused in the server's own shape.
 */
export function createAnswers(history: FixtureHistory): (asked: Asked) => Answered {
  const times = new Map<string, number>();
  const linkState = (path: string) => {
    const { links } = history;
    if (typeof links === "string") return links;
    const asked = (times.get(path) ?? 0) + 1;
    times.set(path, asked);
    return asked <= links.pendingFor ? "pending" : "ready";
  };
  const json = (status: number, body: unknown, headers: Record<string, string> = {}): Answered => ({
    status,
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });
  return ({ method, path, body }) => {
    const url = new URL(path, "http://fixture.invalid");
    const route = url.pathname;
    try {
      if (route === "/prune" || route === "/tests/prune") {
        if (method !== "POST") throw new Refusal(405, "bad-method", `${route} answers POST alone`);
        return json(200, prune(history, route, body));
      }
      if (method !== "GET") throw new Refusal(405, "bad-method", `${route} answers GET alone`);
      if (route === "/links") {
        return history.links === "unavailable"
          ? json(200, {
              state: "unavailable",
              reason: "onevcs is too old to make links",
              found: "0.30.0",
              needs: "0.41.0",
            })
          : json(200, { state: "ready", reason: null, found: "0.41.0", needs: null });
      }
      const answer = route.startsWith("/tests")
        ? testAnswer(history, route, url.searchParams)
        : llmlintAnswer(history, route, url.searchParams);
      if (!answer) throw new Refusal(404, "not-found", `there is no route ${route}`);
      if (route === "/tests") return json(200, answer);
      const state = linkState(path);
      return json(200, state === "ready" ? answer : withoutLinks(answer), { "Llmlint-Links": state });
    } catch (error) {
      if (!(error instanceof Refusal)) throw error;
      return json(error.status, { error: { code: error.code, message: error.message } });
    }
  };
}

/** A running server over a made-up history. */
export interface FixtureServer {
  url: string;
  /** The routes, under `/api`. */
  api: string;
  history: FixtureHistory;
  /** Every request to the API, in order. */
  asked: Asked[];
  /** Answers a request some other way while it is set: by hand, never, by hanging up, or by
   * what a promise comes to; as ever where that is nothing. */
  intercept: ((asked: Asked) => Answered | "never" | "hang up" | Promise<Answered | undefined> | undefined) | undefined;
  /** The files a page asks for that are not there. */
  withheld: RegExp | undefined;
  close: () => Promise<void>;
}

async function bodyOf(request: IncomingMessage): Promise<unknown> {
  const parts: Buffer[] = [];
  for await (const part of request) parts.push(Buffer.from(part));
  const text = Buffer.concat(parts).toString("utf8");
  if (!text) return undefined;
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

/** Serve `history` under `/api`, and `files` beside it, on a port the system chooses. */
export async function serveHistory(
  history: FixtureHistory,
  files: (path: string) => { body: Buffer | string; type: string } | undefined = () => undefined,
): Promise<FixtureServer> {
  const answers = createAnswers(history);
  const held: Pick<FixtureServer, "asked" | "intercept" | "withheld"> = {
    asked: [],
    intercept: undefined,
    withheld: undefined,
  };
  const respond = async (request: IncomingMessage, response: ServerResponse) => {
    const url = new URL(request.url ?? "/", "http://fixture.invalid");
    const { method = "GET" } = request;
    if (!url.pathname.startsWith("/api/")) {
      const file = method === "GET" && !held.withheld?.test(url.pathname) ? files(url.pathname) : undefined;
      response.writeHead(file ? 200 : 404, { "content-type": file?.type ?? "text/plain" });
      response.end(file?.body ?? "not found");
      return;
    }
    const asked = { method, path: `${url.pathname.slice("/api".length)}${url.search}`, body: await bodyOf(request) };
    held.asked.push(asked);
    const answered = (await served.intercept?.(asked)) ?? answers(asked);
    if (answered === "never") return;
    if (answered === "hang up") {
      request.socket.destroy();
      return;
    }
    response.writeHead(answered.status, answered.headers);
    response.end(answered.body);
  };
  const server: Server = createServer((request, response) => {
    respond(request, response).catch((error: unknown) => {
      response.writeHead(500, { "content-type": "text/plain" });
      response.end(String(error));
    });
  });
  await new Promise<void>((ready) => server.listen(0, "127.0.0.1", ready));
  const address = server.address();
  if (typeof address !== "object" || !address) throw new Error("the server listens on no port");
  const url = `http://127.0.0.1:${address.port}`;
  const served: FixtureServer = Object.assign(held, {
    url,
    api: `${url}/api`,
    history,
    close: () =>
      new Promise<void>((closed) => {
        server.close(() => closed());
        server.closeAllConnections();
      }),
  });
  return served;
}
