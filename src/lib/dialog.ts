import { useEffect, useRef, type MouseEvent, type RefObject } from "react";
import { sounds } from "./sounds";

export type DialogDirection = "left" | "right" | "up" | "down";

export interface DialogHandlers {
  onBack?: () => boolean;
  onDirection?: (dir: DialogDirection) => boolean;
  onTab?: (delta: -1 | 1) => boolean;
}

export const FOCUSABLE =
  'a[href],button:not([disabled]),input:not([disabled]):not([type="hidden"]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])';

// Open dialogs, innermost last. Only the top one traps focus and receives
// controller navigation.
const stack: HTMLElement[] = [];
const handlersMap = new WeakMap<HTMLElement, RefObject<DialogHandlers | undefined>>();

export function topDialog(): HTMLElement | null {
  return stack.length > 0 ? stack[stack.length - 1] : null;
}

export function topDialogHandlers(): DialogHandlers | undefined {
  const top = topDialog();
  return top ? handlersMap.get(top)?.current : undefined;
}

export function focusables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (el) => el.getClientRects().length > 0
  );
}

// The control the player was last on in a window, its place among the others, and the control the
// window's view started on then (`data-nav-start`). A button loses the focus when its own operation
// disables it, or when its line is deleted: without this, the next press started over from the top
// of the window
let last: { root: HTMLElement; el: HTMLElement; at: number; start: Element | null } | null = null;

/** Where the view shown in `root` starts, if it says: a capture opened in the album. */
const startOf = (root: HTMLElement) => root.querySelector<HTMLElement>("[data-nav-start]");

/** Where the player is in `root`: the control with the focus, or the one that just lost it. */
function placeIn(root: HTMLElement): HTMLElement | null {
  const active = document.activeElement;
  const el = active === document.body && last?.root === root ? last.el : active;
  return el instanceof HTMLElement && el !== root && root.contains(el) ? el : null;
}

/** Moves focus to the previous/next focusable element inside `root`. */
export function moveFocus(root: HTMLElement, delta: number): boolean {
  const items = focusables(root);
  const from = placeIn(root);
  let next = delta > 0 ? items[0] : items.at(-1);
  if (from) {
    // In the order of the page: `from` is not among them while it is disabled
    const side = delta > 0 ? Node.DOCUMENT_POSITION_FOLLOWING : Node.DOCUMENT_POSITION_PRECEDING;
    const ahead = items.filter((el) => from.compareDocumentPosition(el) & side);
    next = delta > 0 ? ahead[0] : ahead.at(-1);
  } else if (document.activeElement === document.body && last?.root === root) {
    // A new view took the place of the player's: where it starts. The rank of the control gone
    // led, from a capture opened in the album, to the bin of the capture shown
    const start = startOf(root);
    next =
      start && start !== last.start && items.includes(start)
        ? start
        : // Its line was deleted: the one that took its place
          items[Math.min(Math.max(last.at, 0), items.length - 1)];
  }
  if (!next) return false;
  next.focus();
  next.scrollIntoView({ block: "nearest", inline: "nearest" });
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

/** True when `el` left the part of its page on screen: its list was sorted again, or scrolled. */
function scrolledOut(el: HTMLElement): boolean {
  const view = el.closest(".overflow-y-auto")?.getBoundingClientRect();
  if (!view) return false;
  const box = el.getBoundingClientRect();
  const middle = (box.top + box.bottom) / 2;
  return middle < view.top || middle > view.bottom;
}

/**
 * Activates the focused control inside `root` (controller A button). One out of sight is only
 * brought back: A never presses what the player does not see. A controller cannot open a drop-down
 * list: A moves it to its next choice instead, as a change of the player's would.
 */
export function activateFocused(root: HTMLElement): void {
  const el = placeIn(root);
  if (!el || el.matches(":disabled")) return;
  el.focus({ preventScroll: true });
  if (scrolledOut(el)) {
    el.scrollIntoView({ block: "nearest", inline: "nearest" });
    return;
  }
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

// Where the mouse was last pressed on an open window or around it
let pressedOn: EventTarget | null = null;

/**
 * The backdrop of a window: a click on it closes the window. A text selection that starts in a
 * field and ends there does not, though the browser counts it as a click on the backdrop.
 */
export function closeOnBackdrop(onClose: () => void) {
  return {
    onMouseDown: (e: MouseEvent) => {
      pressedOn = e.target;
    },
    onClick: (e: MouseEvent) => {
      if (e.target === e.currentTarget && pressedOn === e.target) onClose();
    },
  };
}

/**
 * Dialog behaviour shared by every modal: initial focus on the dialog,
 * Tab trapped inside it, focus restored to the opener on close.
 * Optional `handlers` lets a modal intercept controller Back / D-Pad / L-R when it is on top.
 */
export function useDialog(
  ref: RefObject<HTMLElement | null>,
  handlers?: DialogHandlers
) {
  const handlersRef = useRef<DialogHandlers | undefined>(handlers);
  handlersRef.current = handlers;

  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    const previous = document.activeElement as HTMLElement | null;
    stack.push(root);
    handlersMap.set(root, handlersRef);
    root.focus({ preventScroll: true });

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || topDialog() !== root) return;
      const items = focusables(root);
      if (items.length === 0) {
        e.preventDefault();
        root.focus();
        return;
      }
      const top = items[0];
      const bottom = items[items.length - 1];
      const active = document.activeElement;
      // The button just pressed is off while it works, the focus fell out of the window: on from its place, where the
      // one after it is now (I-17)
      if (!root.contains(active) && last?.root === root && last.at >= 0) {
        e.preventDefault();
        const here = items.indexOf(last.el);
        const to = e.shiftKey ? (here >= 0 ? here : last.at) - 1 : here >= 0 ? here + 1 : last.at;
        items[(to + items.length) % items.length].focus();
        return;
      }
      if (e.shiftKey && (active === top || active === root)) {
        e.preventDefault();
        bottom.focus();
      } else if (!e.shiftKey && (active === bottom || !root.contains(active))) {
        e.preventDefault();
        top.focus();
      }
    };

    const onFocusIn = (e: FocusEvent) => {
      if (topDialog() !== root) return;
      const target = e.target as HTMLElement;
      if (!root.contains(target)) root.focus({ preventScroll: true });
      else if (target === root) {
        if (last?.root === root) last = null;
      } else {
        last = { root, el: target, at: focusables(root).indexOf(target), start: startOf(root) };
      }
    };

    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("focusin", onFocusIn);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("focusin", onFocusIn);
      handlersMap.delete(root);
      const idx = stack.lastIndexOf(root);
      if (idx >= 0) stack.splice(idx, 1);
      if (previous && document.contains(previous)) {
        previous.focus({ preventScroll: true });
      }
    };
  }, [ref]);
}
