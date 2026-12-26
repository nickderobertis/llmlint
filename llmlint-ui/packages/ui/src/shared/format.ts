/** `url` when it is an http or https address, else nothing: no other scheme is ever a link. */
export function safeUrl(url: string | null | undefined): string | undefined {
  if (!url) return undefined;
  try {
    const { protocol } = new URL(url);
    return protocol === "http:" || protocol === "https:" ? url : undefined;
  } catch {
    return undefined;
  }
}

/** What stands for a fact nobody recorded. */
export const NOT_RECORDED = "Not recorded";

/** A repository as people say it: `owner/name`, without its host. */
export function repositoryName(repository: string | null): string {
  if (repository === null) return NOT_RECORDED;
  const [host, ...rest] = repository.split("/");
  return host?.includes(".") && rest.length > 1 ? rest.join("/") : repository;
}

/** The end of a repository's name, for where its owner is already plain. */
export function shortCommit(commit: string): string {
  return commit.slice(0, 7);
}

const LOCALE = "en-US";
const DAY = 24 * 60 * 60 * 1000;

function dayOf(date: Date): number {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** A day as `Dec 25`, with its year where that is not this one. */
export function formatDay(timestamp: string, now = new Date()): string {
  const date = new Date(timestamp);
  return date.toLocaleDateString(LOCALE, {
    month: "short",
    day: "numeric",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
}

/** A moment as `Today 09:42`, `Yesterday 18:02` or `Dec 25 09:42`. */
export function formatMoment(timestamp: string, now = new Date()): string {
  const date = new Date(timestamp);
  const time = date.toLocaleTimeString(LOCALE, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
  const days = Math.round((dayOf(now) - dayOf(date)) / DAY);
  const day = days === 0 ? "Today" : days === 1 ? "Yesterday" : formatDay(timestamp, now);
  return `${day} ${time}`;
}

/** A moment in full, for a tooltip or a screen reader. */
export function formatFull(timestamp: string): string {
  return new Date(timestamp).toLocaleString(LOCALE, { dateStyle: "long", timeStyle: "short", hourCycle: "h23" });
}

/** Seconds as `52 s` or `2 min 14 s`. */
export function formatSeconds(seconds: number): string {
  const whole = Math.round(seconds);
  if (whole < 1) return "under 1 s";
  return whole < 60 ? `${whole} s` : `${Math.floor(whole / 60)} min ${whole % 60} s`;
}

/** Bytes as `5.6 MB`, in thousands. */
export function formatBytes(bytes: number): string {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${unit === 0 ? value : value.toFixed(1)} ${units[unit]}`;
}

export function formatNumber(value: number): string {
  return value.toLocaleString(LOCALE);
}

/** `1 run`, `2 runs`. */
export function counted(count: number, noun: string, plural = `${noun}s`): string {
  return `${formatNumber(count)} ${count === 1 ? noun : plural}`;
}

/** `a`, `a and b`, `a, b and c`. */
export function listed(items: readonly string[]): string {
  if (items.length < 2) return items.join("");
  return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}
