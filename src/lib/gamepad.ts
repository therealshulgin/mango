import { useEffect, useRef, useState } from "react";

/**
 * The controller Mango reads: one whose layout the browser knows. Anything else plugged in (a wheel,
 * a flight stick, an old joystick) only counts while there is none.
 */
function pickPad(): Gamepad | null {
  const pads = Array.from(navigator.getGamepads?.() ?? []).filter((p) => p?.connected);
  return pads.find((p) => p?.mapping === "standard") ?? pads[0] ?? null;
}

export type PadAction =
  | "left"
  | "right"
  | "up"
  | "down"
  | "confirm"
  | "back"
  | "details"
  | "update"
  | "prevTab"
  | "nextTab";

/**
 * True when the button on the right confirms, as on a Switch console. Otherwise the one at the
 * bottom does, on every controller: B on a Switch one, A on an Xbox one, where the N64's A is in
 * its games. Tried with a Switch controller: that is the button expected to start a game.
 */
export function confirmsOnRight(layout: string): boolean {
  return layout === "nintendo";
}

/** A controller made by Nintendo: its name holds the number of its maker, 057e. */
export function isNintendoPad(padName: string | null): boolean {
  return /057e|pro controller|joy-con|nintendo|switch/i.test(padName ?? "");
}

/** A Sony PlayStation controller (DualShock / DualSense, USB vendor 054c). */
export function isPlayStationPad(padName: string | null): boolean {
  const name = (padName ?? "").trim();
  if (/xbox|045e/i.test(name)) return false;
  return /054c|dualsense|dualshock|playstation|\bps4\b|\bps5\b|^wireless controller\b/i.test(
    name
  );
}

export type GlyphStyle = "nintendo" | "xbox" | "playstation";

/** Resolves which button glyphs to show based on user preference or detected controller. */
export function resolveGlyphStyle(
  glyphPref: string | null | undefined,
  padName: string | null
): GlyphStyle {
  if (glyphPref === "nintendo" || glyphPref === "xbox" || glyphPref === "playstation") {
    return glyphPref;
  }
  if (isNintendoPad(padName)) return "nintendo";
  if (isPlayStationPad(padName)) return "playstation";
  return "xbox";
}

/**
 * The labels printed on the controller in hand for what its buttons do in Mango:
 * supports Nintendo (A/B/X/Y, L/R), Xbox (A/B/X/Y, LB/RB), and PlayStation (✕/○/□/△, L1/R1).
 */
export function padLetters(
  layout: string,
  padName: string | null,
  glyphPref?: string | null
) {
  const style = resolveGlyphStyle(glyphPref, padName);
  const [bottom, right, left, top, prevTab, nextTab] =
    style === "nintendo"
      ? ["B", "A", "Y", "X", "L", "R"]
      : style === "playstation"
        ? ["✕", "○", "□", "△", "L1", "R1"]
        : ["A", "B", "X", "Y", "LB", "RB"];
  return confirmsOnRight(layout)
    ? { confirm: right, back: bottom, details: top, update: left, prevTab, nextTab, style }
    : { confirm: bottom, back: right, details: left, update: top, prevTab, nextTab, style };
}

interface UseGamepadOptions {
  layout: "auto" | "nintendo" | "xbox" | string;
  onAction: (action: PadAction) => void;
  enabled?: boolean;
}

export function useGamepad({ layout, onAction, enabled = true }: UseGamepadOptions) {
  const [padName, setPadName] = useState<string | null>(null);
  const callbackRef = useRef(onAction);
  callbackRef.current = onAction;

  const layoutRef = useRef(layout);
  layoutRef.current = layout;

  useEffect(() => {
    let rafId = 0;
    let polling = false;
    const prevButtons: Record<number, boolean> = {};
    const repeatAt: Record<string, number> = {};
    // Axes seen at rest, for a device of an unknown layout: its pedals stay at one end of theirs,
    // which would read as a direction held down
    const rested = new Set<number>();
    // The press that quit a game may still be down when Mango comes back: it is not for Mango
    let readFrom = 0;

    const resetState = () => {
      for (const k of Object.keys(prevButtons)) delete prevButtons[Number(k)];
      for (const k of Object.keys(repeatAt)) delete repeatAt[k];
    };

    const stopPolling = () => {
      if (polling) {
        cancelAnimationFrame(rafId);
        rafId = 0;
        polling = false;
      }
      resetState();
    };

    // A controller the browser stops showing for a moment (Mango behind a game, the game taking
    // the controller) comes back without a new "connected" event: it is looked for again, every
    // second while none is seen, and when Mango comes back to the front
    let retryId = 0;
    const stopRetry = () => {
      if (retryId) {
        window.clearTimeout(retryId);
        retryId = 0;
      }
    };
    const retryLater = () => {
      stopRetry();
      retryId = window.setTimeout(() => {
        retryId = 0;
        refreshPads();
      }, 1000);
    };

    const triggerWithRepeat = (action: PadAction, active: boolean, now: number) => {
      if (!active) {
        delete repeatAt[action];
        return;
      }
      if (repeatAt[action] === undefined) {
        callbackRef.current(action);
        repeatAt[action] = now + 340;
      } else if (now >= repeatAt[action]) {
        callbackRef.current(action);
        repeatAt[action] = now + 115;
      }
    };

    /** Takes the buttons down now as already pressed. */
    const seed = (pad: Gamepad) =>
      pad.buttons.forEach((btn, idx) => {
        prevButtons[idx] = btn?.pressed ?? false;
      });

    const axis = (pad: Gamepad, idx: number) => {
      const value = pad.axes[idx] ?? 0;
      if (Math.abs(value) < 0.3) rested.add(idx);
      return pad.mapping === "standard" || rested.has(idx) ? value : 0;
    };

    const poll = (now: number) => {
      const pad = pickPad();
      if (!pad || !enabled) {
        stopPolling();
        if (!pad) setPadName(null);
        if (enabled) retryLater();
        return;
      }

      if (document.hasFocus() && now >= readFrom) {
        const b = pad.buttons;
        const ax = axis(pad, 0);
        const ay = axis(pad, 1);

        triggerWithRepeat("left", (b[14]?.pressed ?? false) || ax < -0.55, now);
        triggerWithRepeat("right", (b[15]?.pressed ?? false) || ax > 0.55, now);
        triggerWithRepeat("up", (b[12]?.pressed ?? false) || ay < -0.55, now);
        triggerWithRepeat("down", (b[13]?.pressed ?? false) || ay > 0.55, now);

        // The browser numbers them by place: 0 bottom, 1 right, 2 left, 3 top
        const onRight = confirmsOnRight(layoutRef.current);
        const confirmIdx = onRight ? 1 : 0;
        const backIdx = onRight ? 0 : 1;
        const detailsIdx = onRight ? 3 : 2;
        const updateIdx = onRight ? 2 : 3;

        const edge = (idx: number, act: PadAction) => {
          const pressed = b[idx]?.pressed ?? false;
          if (pressed && !prevButtons[idx]) {
            callbackRef.current(act);
          }
          prevButtons[idx] = pressed;
        };

        edge(confirmIdx, "confirm");
        edge(backIdx, "back");
        edge(detailsIdx, "details");
        edge(updateIdx, "update");
        edge(4, "prevTab"); // L / LB
        edge(5, "nextTab"); // R / RB
      } else {
        resetState();
        seed(pad);
      }

      rafId = requestAnimationFrame(poll);
    };

    const startPolling = () => {
      if (!polling && enabled) {
        polling = true;
        rafId = requestAnimationFrame(poll);
      }
    };

    const refreshPads = () => {
      const active = pickPad();
      setPadName(active ? active.id : null);
      rested.clear();
      if (active && enabled) {
        stopRetry();
        // Seed currently held buttons so connecting/waking doesn't misfire an action
        seed(active);
        startPolling();
      } else {
        stopPolling();
        if (enabled) retryLater();
      }
    };

    const handleBlur = () => {
      resetState();
    };
    const handleFocus = () => {
      readFrom = performance.now() + 200;
      refreshPads();
    };
    const handleVisible = () => {
      if (document.visibilityState === "visible") refreshPads();
    };

    window.addEventListener("gamepadconnected", refreshPads);
    window.addEventListener("gamepaddisconnected", refreshPads);
    window.addEventListener("blur", handleBlur);
    window.addEventListener("focus", handleFocus);
    document.addEventListener("visibilitychange", handleVisible);
    refreshPads();

    return () => {
      stopPolling();
      stopRetry();
      document.removeEventListener("visibilitychange", handleVisible);
      window.removeEventListener("gamepadconnected", refreshPads);
      window.removeEventListener("gamepaddisconnected", refreshPads);
      window.removeEventListener("blur", handleBlur);
      window.removeEventListener("focus", handleFocus);
    };
  }, [enabled]);

  return { padName };
}
