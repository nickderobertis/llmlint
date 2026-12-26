import type { ReactNode } from "react";
import type { RuleVersion } from "../data/types.ts";
import { formatDay } from "../shared/format.ts";
import { cx, type Styled } from "../shared/ui.tsx";

/** Props of {@link RuleVersions}. */
export interface RuleVersionsProps extends Styled<"version" | "dates" | "text"> {
  /** A rule's wordings, newest first, as its history gives them. */
  versions: readonly RuleVersion[];
}

/** Each wording a rule has had, with the dates it was judged by. Two may overlap, since repositories
 * take a new one at different times. */
export function RuleVersions({ versions, className, classNames }: RuleVersionsProps): ReactNode {
  if (versions.length === 0) return <p className="llmlint-quiet">No wording recorded</p>;
  return (
    <ol className={cx("llmlint-view llmlint-versions", className)} aria-label="Wordings, newest first">
      {versions.map((version) => (
        <li key={version.digest} className={classNames?.version}>
          <p className={cx("llmlint-quiet", classNames?.dates)} suppressHydrationWarning>
            First seen {formatDay(version.first_seen)}, last seen {formatDay(version.last_seen)}
          </p>
          <p className={classNames?.text}>{version.description}</p>
        </li>
      ))}
    </ol>
  );
}
