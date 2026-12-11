import { useCallback, useEffect, useRef, useState } from "react";
import { isDeliberateConfirm } from "../lib/confirm";
import { sounds } from "../lib/sounds";

/** How long a button waits for its second press. */
const WAIT_MS = 3500;

/**
 * A button that acts on its second press: the first one arms it, and its label asks. `armed` is the
 * key of the button that waits, for a list of them.
 */
export function useConfirm() {
  const [armed, setArmed] = useState<string | null>(null);
  const armedAtRef = useRef(0);
  const timerRef = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timerRef.current), []);

  const press = useCallback(
    (key: string, act: () => void) => {
      if (armed === key) {
        if (!isDeliberateConfirm(armedAtRef.current)) return;
        window.clearTimeout(timerRef.current);
        setArmed(null);
        act();
        return;
      }
      sounds.tick();
      armedAtRef.current = Date.now();
      setArmed(key);
      window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => setArmed(null), WAIT_MS);
    },
    [armed]
  );

  return { armed, press };
}
