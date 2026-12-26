import type { ReactNode } from "react";
import type { Source } from "../data/types.ts";
import { NOT_RECORDED, repositoryName, shortCommit } from "../shared/format.ts";
import { cx, ExternalLink, type Styled } from "../shared/ui.tsx";

const COMMIT = /^[0-9a-f]{40,64}$/;

/** Whose rules a source holds: its repository, else its file. */
export function sourceName(source: Source): string {
  return source.repository ? repositoryName(source.repository) : source.id.replace(/^local:/, "") || NOT_RECORDED;
}

/** `plugin v2.1.0`, `plugin at main`, `own rules at 6093eb7`. */
export function versionText(source: Source): string {
  const at = source.ref && (COMMIT.test(source.ref) ? shortCommit(source.ref) : source.ref);
  const what = source.kind === "plugin" ? "plugin" : "own rules";
  if (source.version) return `${what} v${source.version}`;
  if (at) return `${what} at ${at}`;
  return `${what}, version not recorded`;
}

/** Props of {@link SourceLink}. */
export interface SourceLinkProps extends Styled {
  source: Source;
  /** The line of the file, counted from 1. */
  line?: number | null | undefined;
  /** Where a person can read that line; the file's own address when absent. */
  url?: string | null | undefined;
}

/** The file that declares something, linked to where a person can read it. */
export function SourceLink({ source, line, url, className }: SourceLinkProps): ReactNode {
  const file = source.path ?? NOT_RECORDED;
  const text = line ? `${file}:${line}` : file;
  return (
    <ExternalLink
      url={url === undefined ? source.url : url}
      className={cx("llmlint-code-text llmlint-source-link", className)}
      label={`${text} in ${sourceName(source)}, definition`}
    >
      {text}
    </ExternalLink>
  );
}

/** A source's name with its version beside it. */
export function SourceName({ source, className }: { source: Source } & Styled): ReactNode {
  return (
    <span className={cx("llmlint-source", className)}>
      <span title={source.id}>{sourceName(source)}</span> <span className="llmlint-quiet">{versionText(source)}</span>
    </span>
  );
}
