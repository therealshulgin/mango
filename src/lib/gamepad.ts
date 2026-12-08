import { useEffect, useRef, useState } from "react";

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

interface UseGamepadOptions {
  layout: "nintendo" | "xbox" | string;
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

    const poll = (now: number) => {
      const pads = navigator.getGamepads ? navigator.getGamepads() : [];
      const pad = Array.from(pads).find((p) => p && p.connected);
      if (!pad || !enabled) {
        stopPolling();
        if (!pad) setPadName(null);
        return;
      }

      if (document.hasFocus()) {
        const b = pad.buttons;
        const ax = pad.axes[0] ?? 0;
        const ay = pad.axes[1] ?? 0;

        triggerWithRepeat("left", (b[14]?.pressed ?? false) || ax < -0.55, now);
        triggerWithRepeat("right", (b[15]?.pressed ?? false) || ax > 0.55, now);
        triggerWithRepeat("up", (b[12]?.pressed ?? false) || ay < -0.55, now);
        triggerWithRepeat("down", (b[13]?.pressed ?? false) || ay > 0.55, now);

        const isNintendo = layoutRef.current === "nintendo";
        const confirmIdx = isNintendo ? 1 : 0; // East on Nintendo, South on Xbox
        const backIdx = isNintendo ? 0 : 1;
        const detailsIdx = isNintendo ? 3 : 2; // North/X on Nintendo, West/X on Xbox
        const updateIdx = isNintendo ? 2 : 3;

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
      const pads = navigator.getGamepads ? navigator.getGamepads() : [];
      const active = Array.from(pads).find((p) => p && p.connected);
      setPadName(active ? active.id : null);
      if (active && enabled) {
        // Seed currently held buttons so connecting/waking doesn't misfire an action
        active.buttons.forEach((btn, idx) => {
          prevButtons[idx] = btn?.pressed ?? false;
        });
        startPolling();
      } else {
        stopPolling();
      }
    };

    const handleBlur = () => {
      resetState();
    };

    window.addEventListener("gamepadconnected", refreshPads);
    window.addEventListener("gamepaddisconnected", refreshPads);
    window.addEventListener("blur", handleBlur);
    refreshPads();

    return () => {
      stopPolling();
      window.removeEventListener("gamepadconnected", refreshPads);
      window.removeEventListener("gamepaddisconnected", refreshPads);
      window.removeEventListener("blur", handleBlur);
    };
  }, [enabled]);

  return { padName };
}
