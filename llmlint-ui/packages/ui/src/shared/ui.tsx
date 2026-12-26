import { createContext, type ReactNode, useContext, useMemo } from "react";
import { safeUrl } from "./format.ts";

/** What a consumer's link component is given. */
export interface LinkProps {
  href: string;
  children: ReactNode;
  className?: string | undefined;
  /** Whether it leaves the page for another site, such as a commit's host. */
  external?: boolean | undefined;
  "aria-label"?: string | undefined;
  "aria-current"?: "page" | "true" | undefined;
}

/** Draws a link: a consumer's router link, or a plain anchor by default. */
export type RenderLink = (props: LinkProps) => ReactNode;

/** Something of llmlint's a view can lead to. */
export type Target =
  | { view: "rules" }
  | { view: "rule"; rule: string }
  | { view: "runs" }
  /** `at` is a line of the run's diff, `part` a section of the run. */
  | { view: "run"; run: string; at?: { path: string; line: number }; part?: "diff" }
  | { view: "conversation"; run: string; index: number; rule?: string };

/** The address of a target; `undefined` where the product shows no such view. */
export type HrefFor = (target: Target) => string | undefined;

/** What every component reads from its surroundings. */
export interface UiSettings {
  renderLink?: RenderLink | undefined;
  hrefFor?: HrefFor | undefined;
}

/** The settings, each its default where nothing gave one. */
interface SettingsInForce {
  renderLink: RenderLink;
  hrefFor: HrefFor;
}

const SettingsContext = createContext<SettingsInForce>({ renderLink: defaultLink, hrefFor: () => undefined });

/** Gives every component below it the consumer's link component and addresses. */
export function UiSettingsProvider({
  renderLink,
  hrefFor,
  children,
}: UiSettings & { children?: ReactNode }): ReactNode {
  const outer = useContext(SettingsContext);
  const value = useMemo(
    () => ({ renderLink: renderLink ?? outer.renderLink, hrefFor: hrefFor ?? outer.hrefFor }),
    [renderLink, hrefFor, outer],
  );
  return <SettingsContext.Provider value={value}>{children}</SettingsContext.Provider>;
}

/** The settings in force: a component's own over its surroundings'. */
export function useUiSettings(own: UiSettings = {}): SettingsInForce {
  const outer = useContext(SettingsContext);
  return { renderLink: own.renderLink ?? outer.renderLink, hrefFor: own.hrefFor ?? outer.hrefFor };
}

function defaultLink({ external, children, ...rest }: LinkProps): ReactNode {
  return (
    <a {...rest} {...(external ? { target: "_blank", rel: "noreferrer noopener" } : {})}>
      {children}
    </a>
  );
}

/**
 * An address outside the page, a link only when it is http or https. The arrow's room is held
 * without one too, so an address that arrives after its row moves nothing.
 */
export function ExternalLink({
  url,
  children,
  className,
  label,
}: {
  url: string | null | undefined;
  children: ReactNode;
  className?: string | undefined;
  label?: string | undefined;
}): ReactNode {
  const { renderLink } = useUiSettings();
  const href = safeUrl(url);
  const body = (
    <>
      {children}
      <span className={cx("llmlint-out", !href && "llmlint-out-none")} aria-hidden="true">
        {href ? "↗" : ""}
      </span>
    </>
  );
  if (!href) return <span className={className}>{body}</span>;
  return renderLink({ href, children: body, className, external: true, "aria-label": label });
}

/** A link to one of the product's own views, plain text where it has no address. */
export function OwnLink({
  to,
  children,
  className,
  label,
}: {
  to: Target | string | undefined;
  children: ReactNode;
  className?: string | undefined;
  label?: string | undefined;
}): ReactNode {
  const { renderLink, hrefFor } = useUiSettings();
  const href = typeof to === "object" ? hrefFor(to) : to;
  if (href === undefined) return <span className={className}>{children}</span>;
  return renderLink({ href, children, className, "aria-label": label });
}

/** Class names joined, falsy ones left out. */
export function cx(...names: (string | false | null | undefined)[]): string {
  return names.filter(Boolean).join(" ");
}

/** Per-part class names a component takes. */
export type PartClassNames<Part extends string> = Partial<Record<Part, string>>;

/** The class names a component's root and parts take. */
export interface Styled<Part extends string = never> {
  className?: string | undefined;
  classNames?: PartClassNames<Part> | undefined;
}
