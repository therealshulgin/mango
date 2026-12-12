import { listen } from "@tauri-apps/api/event";
import { LINUX } from "./system";

/** A controller as Mango reads it on Linux (`pads_linux.rs`). */
interface PadState {
  id: string;
  /** One bit a button, numbered as in the browsers' "standard" layout. */
  buttons: number;
  axes: [number, number];
}

const BUTTONS = 17;

function asGamepad({ id, axes }: PadState, buttons: number): Gamepad {
  return {
    id,
    index: 0,
    connected: true,
    mapping: "standard",
    timestamp: performance.now(),
    axes: [axes[0], axes[1], 0, 0],
    buttons: Array.from({ length: BUTTONS }, (_, i) => {
      const pressed = (buttons & (1 << i)) !== 0;
      return { pressed, touched: pressed, value: pressed ? 1 : 0 };
    }),
  } as unknown as Gamepad;
}

/**
 * On Linux, the page's gamepads are the ones Mango reads from the system: WebKit does not see the
 * D-pad of a Switch Pro Controller, and mixes up two buttons. The rest of the interface reads them
 * as anywhere else, once an image: a press shorter than that counts as down until it is read.
 */
export function readPadsThroughMango(): void {
  if (!LINUX) return;
  let pad: PadState | null = null;
  let unread = 0;
  const read = () => {
    if (!pad) return [null];
    const now = asGamepad(pad, pad.buttons | unread);
    unread = 0;
    return [now];
  };
  Object.defineProperty(navigator, "getGamepads", { configurable: true, value: read });
  listen<PadState | null>("pad", ({ payload }) => {
    const before = pad?.id;
    pad = payload;
    unread = payload ? unread | payload.buttons : 0;
    if (before !== pad?.id) window.dispatchEvent(new Event(pad ? "gamepadconnected" : "gamepaddisconnected"));
  }).catch(() => {});
}
