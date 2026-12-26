import type { ReactNode } from "react";
import { createRoot } from "react-dom/client";

/** The page's own query, which chooses what it shows. */
export const query = new URLSearchParams(window.location.search);

/** Draws `node` as the page, dark where the query asks. */
export function show(node: ReactNode): void {
  if (query.get("theme") === "dark") document.documentElement.classList.add("dark");
  const page = document.querySelector("#page");
  if (!page) throw new Error("the page holds no #page");
  createRoot(page).render(node);
}
