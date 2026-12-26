/** Marks what a diff shows beside its own text: numbers, notes, words for a screen reader. */
export const ASIDE = { "data-llmlint-aside": "" };

/** The diff's own text within `fragment`, a copy of what a person selected. */
export function copiedText(fragment: DocumentFragment): string {
  for (const aside of fragment.querySelectorAll("[data-llmlint-aside]")) aside.remove();
  const rows = [...fragment.querySelectorAll<HTMLElement>("[data-llmlint-row]")];
  if (rows.length === 0) return fragment.textContent ?? "";
  return rows.map((row) => row.dataset.llmlintCopy ?? row.textContent ?? "").join("\n");
}
