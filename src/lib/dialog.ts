import { useEffect, type RefObject } from "react";
import { sounds } from "./sounds";

export const FOCUSABLE =
  'a[href],button:not([disabled]),input:not([disabled]):not([type="hidden"]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])';

// Open dialogs, innermost last. Only the top one traps focus and receives
// controller navigation.
const stack: HTMLElement[] = [];

export function topDialog(): HTMLElement | null {
  return stack.length > 0 ? stack[stack.length - 1] : null;
}

export function focusables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (el) => el.getClientRects().length > 0
  );
}

/** Moves focus to the previous/next focusable element inside `root`. */
export function moveFocus(root: HTMLElement, delta: number): boolean {
  const items = focusables(root);
  if (items.length === 0) return false;
  const current = items.indexOf(document.activeElement as HTMLElement);
  const next =
    current < 0
      ? delta > 0
        ? 0
        : items.length - 1
      : Math.min(items.length - 1, Math.max(0, current + delta));
  if (next === current) return false;
  items[next].focus();
  items[next].scrollIntoView({ block: "nearest", inline: "nearest" });
  return true;
}

/**
 * The choice after `selected` among a list's options, wrapping around and skipping disabled
 * ones (the "unknown value" an .ini setting may show); -1 when there is none.
 */
export function nextEnabledIndex(disabled: boolean[], selected: number): number {
  const n = disabled.length;
  for (let step = 1; step <= n; step++) {
    const i = (((selected + step) % n) + n) % n;
    if (!disabled[i]) return i;
  }
  return -1;
}

/**
 * Activates the focused control inside `root` (controller A button). A controller cannot open
 * a drop-down list: A moves it to its next choice instead, as a change of the player's would.
 */
export function activateFocused(root: HTMLElement): void {
  const el = document.activeElement as HTMLElement | null;
  if (!el || el === root || !root.contains(el)) return;
  if (el instanceof HTMLSelectElement) {
    const options = Array.from(el.options);
    const next = nextEnabledIndex(
      options.map((o) => o.disabled),
      el.selectedIndex
    );
    if (next < 0 || next === el.selectedIndex) return;
    el.selectedIndex = next;
    el.dispatchEvent(new Event("change", { bubbles: true }));
    sounds.tick();
    return;
  }
  if (el.tagName === "TEXTAREA") return;
  if (el.tagName === "INPUT") {
    const type = (el as HTMLInputElement).type;
    if (type !== "checkbox" && type !== "radio") return;
  }
  el.click();
}

/**
 * Dialog behaviour shared by every modal: initial focus on the dialog,
 * Tab trapped inside it, focus restored to the opener on close.
 */
export function useDialog(ref: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    const previous = document.activeElement as HTMLElement | null;
    stack.push(root);
    root.focus({ preventScroll: true });

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || topDialog() !== root) return;
      const items = focusables(root);
      if (items.length === 0) {
        e.preventDefault();
        root.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement;
      if (e.shiftKey && (active === first || active === root)) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && (active === last || !root.contains(active))) {
        e.preventDefault();
        first.focus();
      }
    };

    const onFocusIn = (e: FocusEvent) => {
      if (topDialog() !== root) return;
      const target = e.target as Node | null;
      if (target && !root.contains(target)) root.focus({ preventScroll: true });
    };

    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("focusin", onFocusIn);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("focusin", onFocusIn);
      const idx = stack.lastIndexOf(root);
      if (idx >= 0) stack.splice(idx, 1);
      if (previous && document.contains(previous)) {
        previous.focus({ preventScroll: true });
      }
    };
  }, [ref]);
}
