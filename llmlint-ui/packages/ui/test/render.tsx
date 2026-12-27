import { act, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";

const mounted: { root: Root; container: HTMLElement }[] = [];

/** Lets what was asked be answered and drawn. */
export async function settle(ms = 0): Promise<void> {
  await act(() => new Promise((done) => setTimeout(done, ms)));
}

/** Waits until `there` is, drawing meanwhile, and fails naming `what` where it never comes. */
export async function appears(what: string, there: () => boolean, withinMs = 20_000): Promise<void> {
  const until = Date.now() + withinMs;
  while (!there()) {
    if (Date.now() > until) throw new Error(`${what} did not appear within ${withinMs / 1000} s`);
    await settle(10);
  }
}

/** Mounts `node` into the document as a page would, and answers its container once it has settled. */
export async function render(node: ReactNode): Promise<HTMLElement> {
  const container = document.createElement("div");
  document.body.append(container);
  const root = createRoot(container);
  mounted.push({ root, container });
  await act(async () => root.render(node));
  await settle(20);
  return container;
}

/** Unmounts everything `render` mounted; the preload runs it after every test. */
export async function cleanup(): Promise<void> {
  for (const { root, container } of mounted.splice(0)) {
    await act(async () => root.unmount());
    container.remove();
  }
  window.location.hash = "";
}

/** The words of an element as one line. */
export const words = (element: Element | null | undefined) => element?.textContent?.replace(/\s+/g, " ").trim() ?? "";

function control(container: ParentNode, role: "button" | "link", name: string): HTMLElement {
  const nameOf = (each: Element) => each.getAttribute("aria-label") ?? words(each);
  const all = [...container.querySelectorAll<HTMLElement>(role === "button" ? "button" : "a")];
  const found = all.find((each) => nameOf(each) === name) ?? all.find((each) => nameOf(each).startsWith(name));
  if (!found) throw new Error(`no ${role} named ${name}`);
  return found;
}

/** Presses the button named so. */
export async function press(container: ParentNode, name: string): Promise<void> {
  await act(async () => control(container, "button", name).click());
  await settle(20);
}

/** Lets `does` happen to the page, and what comes of it settle. */
export async function happen(does: () => void): Promise<void> {
  await act(async () => does());
  await settle(20);
}

/** Follows the link named so. */
export async function follow(container: ParentNode, name: string): Promise<void> {
  const href = control(container, "link", name).getAttribute("href") ?? "";
  await act(async () => {
    window.location.hash = href;
    window.dispatchEvent(new Event("hashchange"));
  });
  await settle(20);
}

/** Chooses `value` in the choice named `label`. */
export async function choose(container: ParentNode, label: string, value: string): Promise<void> {
  const select = container.querySelector<HTMLSelectElement>(`select[aria-label="${label}"]`);
  if (!select) throw new Error(`no choice named ${label}`);
  await act(async () => {
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await settle(20);
}

/** Puts `text` into `field` as a person's typing does, waiting for no pause of theirs. */
export async function enter(field: HTMLInputElement | null, text: string): Promise<void> {
  if (!field) throw new Error("no field to type into");
  await act(async () => {
    // React watches the element's own setter to tell a person's typing from its own drawing.
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(field, text);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

/** Types `text` into the field named `label`, and waits as long as a person's pause. */
export async function type(container: ParentNode, label: string, text: string): Promise<void> {
  await enter(container.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`), text);
  await settle(320);
}
