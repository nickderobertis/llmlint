import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { cx, type Styled } from "./ui.tsx";

/** Props of {@link Hint}. */
export interface HintProps extends Styled<"button" | "panel"> {
  /** What it explains, its button's accessible name, such as "About ignored". */
  label: string;
  /** The explanation. */
  children: ReactNode;
}

/** Whether an explanation is open, and what opens and closes it. */
function useHint() {
  const root = useRef<HTMLSpanElement>(null);
  // `pinned` is a tap or a key's: leaving with the pointer does not close it.
  const [open, setOpen] = useState<false | "hover" | "pinned">(false);
  const panel = useRef<HTMLSpanElement>(null);
  const wasOpen = useRef<false | "hover" | "pinned">(false);

  useEffect(() => {
    if (!open) return;
    // Beside the page's edge it moves back onto the page.
    const box = panel.current?.getBoundingClientRect();
    if (box) {
      const over = Math.min(0, document.documentElement.clientWidth - 8 - box.right);
      panel.current?.style.setProperty("--llmlint-hint-shift", `${Math.max(over, 8 - box.left)}px`);
    }
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // The dialog or panel it stands in stays open: this Escape was for the explanation.
      event.stopPropagation();
      event.preventDefault();
      setOpen(false);
    };
    const onPointer = (event: PointerEvent) => {
      if (event.target instanceof Node && !root.current?.contains(event.target)) setOpen(false);
    };
    document.addEventListener("keydown", onKey, true);
    document.addEventListener("pointerdown", onPointer);
    return () => {
      document.removeEventListener("keydown", onKey, true);
      document.removeEventListener("pointerdown", onPointer);
    };
  }, [open]);
  return { root, panel, open, setOpen, wasOpen };
}

/**
 * An explanation kept off the page until wanted: it opens on hover, on tap and on keyboard focus,
 * and closes on Escape, on leaving and on a second tap.
 */
export function Hint({ label, children, className, classNames }: HintProps): ReactNode {
  const id = useId();
  const { root, panel, open, setOpen, wasOpen } = useHint();
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: hovering only opens the explanation early for a pointer; the button inside opens it by tap and keyboard focus
    <span
      ref={root}
      className={cx("llmlint-hint", className)}
      onMouseEnter={() => setOpen((was) => was || "hover")}
      onMouseLeave={() => setOpen((was) => (was === "hover" ? false : was))}
    >
      <button
        type="button"
        className={cx("llmlint-hint-button", classNames?.button)}
        aria-label={label}
        aria-expanded={open !== false}
        aria-describedby={open ? id : undefined}
        // A press focuses before it clicks, so the click asks how things stood before both.
        onPointerDown={() => {
          wasOpen.current = open;
        }}
        onKeyDown={() => {
          wasOpen.current = open;
        }}
        onFocus={() => setOpen("pinned")}
        onBlur={() => setOpen(false)}
        onClick={() => setOpen(wasOpen.current === "pinned" ? false : "pinned")}
      >
        <span aria-hidden="true">i</span>
      </button>
      {open ? (
        <span ref={panel} role="tooltip" id={id} className={cx("llmlint-hint-panel", classNames?.panel)}>
          {children}
        </span>
      ) : null}
    </span>
  );
}
