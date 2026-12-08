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
    const refreshPads = () => {
      const pads = navigator.getGamepads ? navigator.getGamepads() : [];
      const active = Array.from(pads).find((p) => p && p.connected);
      setPadName(active ? active.id : null);
    };

    window.addEventListener("gamepadconnected", refreshPads);
    window.addEventListener("gamepaddisconnected", refreshPads);
    refreshPads();

    let rafId = 0;
    const prevButtons: Record<number, boolean> = {};
    const repeatAt: Record<string, number> = {};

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
      if (enabled && document.hasFocus()) {
        const pads = navigator.getGamepads ? navigator.getGamepads() : [];
        const pad = Array.from(pads).find((p) => p && p.connected);
        if (pad) {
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
        }
      }
      rafId = requestAnimationFrame(poll);
    };

    rafId = requestAnimationFrame(poll);
    return () => {
      cancelAnimationFrame(rafId);
      window.removeEventListener("gamepadconnected", refreshPads);
      window.removeEventListener("gamepaddisconnected", refreshPads);
    };
  }, [enabled]);

  return { padName };
}
