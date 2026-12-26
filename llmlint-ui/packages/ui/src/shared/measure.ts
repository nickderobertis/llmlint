import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";

// A server draws no layout and warns about the hook that reads it.
const useLayout = typeof document === "undefined" ? useEffect : useLayoutEffect;

/** The width an element is given, in CSS pixels; `undefined` until it is on a page. */
export function useWidth<E extends HTMLElement>(): [RefObject<E | null>, number | undefined] {
  const element = useRef<E>(null);
  const [width, setWidth] = useState<number>();
  useLayout(() => {
    const measured = element.current;
    if (!measured) return;
    const read = () => setWidth(measured.getBoundingClientRect().width);
    read();
    if (typeof ResizeObserver === "undefined") return;
    const resized = new ResizeObserver(read);
    resized.observe(measured);
    return () => resized.disconnect();
  }, []);
  return [element, width];
}
