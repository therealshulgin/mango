/**
 * Draws one of Mango's windows with the real React on the page of `dom.ts`, and plays the
 * controller on it as `useAppNavigation` does in a window: a direction the window does not keep
 * moves to the previous or next control (`moveInWindow`), A presses the one the player is on
 * (`activateFocused`).
 */
/* eslint-disable @typescript-eslint/no-explicit-any */
import { fakeDocument, fakeWindow } from "./dom";
import React, { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { activateFocused, topDialog, topDialogHandlers } from "../../src/lib/dialog";
import { moveInWindow } from "../../src/lib/gridNav";

/** What the backend answers to each command; a command it does not know fails. */
export type Backend = (cmd: string, args: Record<string, unknown>) => unknown;

const callbacks = new Map<number, (message: unknown) => void>();
const listening: { event: string; handler: number }[] = [];
let lastId = 0;

/** Puts `backend` behind `invoke`, as Tauri does for the real one, and its events behind `listen`. */
export function useBackend(backend: Backend): void {
  (fakeWindow as any).__TAURI_INTERNALS__ = {
    invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === "plugin:event|listen") {
        listening.push({ event: String(args.event), handler: Number(args.handler) });
        return ++lastId;
      }
      if (cmd === "plugin:event|unlisten") return null;
      return backend(cmd, args);
    },
    transformCallback: (callback: (message: unknown) => void) => {
      callbacks.set(++lastId, callback);
      return lastId;
    },
    convertFileSrc: (path: string, protocol = "asset") =>
      `${protocol}://localhost/${encodeURIComponent(path)}`,
  };
  (fakeWindow as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
}

/** The backend tells the page `event`, as `app.emit` does. */
export async function emit(event: string, payload: unknown): Promise<void> {
  await act(async () => {
    for (const l of listening) {
      if (l.event === event) callbacks.get(l.handler)?.({ event, id: l.handler, payload });
    }
  });
  await settle();
}

let root: Root | null = null;

/** Draws `element` alone on the page, its effects and the backend's answers included. */
export async function render(element: React.ReactElement): Promise<HTMLElement> {
  await cleanup();
  const container = fakeDocument.createElement("div");
  fakeDocument.body.appendChild(container);
  const created = createRoot(container);
  root = created;
  await act(async () => {
    created.render(element);
  });
  await settle();
  return container;
}

/** Draws `element` again in place of the last one, as a new render of the same page. */
export async function rerender(element: React.ReactElement): Promise<void> {
  const current = root;
  if (!current) throw new Error("nothing drawn yet");
  await act(async () => {
    current.render(element);
  });
  await settle();
}

/** Takes the page down, and with it the windows' listeners and timers. */
export async function cleanup(): Promise<void> {
  const current = root;
  root = null;
  if (current) {
    await act(async () => {
      current.unmount();
    });
  }
  for (const child of [...fakeDocument.body.childNodes]) child.remove();
}

/** Lets the promises answered by the backend and what they set off come to an end. */
export async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
  }
}

export type PadAction = "up" | "down" | "left" | "right" | "confirm";

/** One press on the controller, on the window on top, as `useAppNavigation` handles it there. */
export async function pad(action: PadAction): Promise<void> {
  await act(async () => {
    const dlg = topDialog();
    if (!dlg) throw new Error("no window is open");
    if (action === "confirm") {
      activateFocused(dlg);
      return;
    }
    if (topDialogHandlers()?.onDirection?.(action)) return;
    moveInWindow(dlg, action === "left" || action === "up" ? -1 : 1);
  });
  await settle();
}

/** A click of the mouse. */
export async function click(el: Element): Promise<void> {
  await act(async () => {
    (el as HTMLElement).click();
  });
  await settle();
}

/** A key pressed on the keyboard, where the focus is. */
export async function key(name: string): Promise<void> {
  const Ev = (fakeWindow as any).KeyboardEvent;
  await act(async () => {
    const target = fakeDocument.activeElement ?? fakeDocument.body;
    target.dispatchEvent(new Ev("keydown", { key: name, bubbles: true, cancelable: true }));
  });
  await settle();
}

/** The control that has the focus, by what it says (its text, or its label for an icon). */
export function focusedLabel(): string {
  const el = fakeDocument.activeElement as HTMLElement | null;
  if (!el || el === fakeDocument.body) return "(nothing)";
  return labelOf(el);
}

export function labelOf(el: Element): string {
  return (
    el.getAttribute("aria-label") ||
    el.textContent?.trim() ||
    el.getAttribute("title") ||
    el.tagName.toLowerCase()
  );
}

/** The buttons of the page whose text or label is `label`. */
export function buttons(label: string): HTMLElement[] {
  return (fakeDocument.querySelectorAll("button") as unknown as HTMLElement[]).filter(
    (b) => labelOf(b) === label
  );
}

/** The one button of the page whose text or label is `label`. */
export function button(label: string): HTMLElement {
  const found = buttons(label);
  if (found.length !== 1) throw new Error(`${found.length} button(s) "${label}" on the page`);
  return found[0];
}

/** Moves Mango's clock forward: a second press only counts 600 ms after the first one. */
export async function later(ms: number): Promise<void> {
  const now = Date.now;
  const shifted = now() + ms;
  const base = now();
  Date.now = () => shifted + (now() - base);
  await settle();
}
