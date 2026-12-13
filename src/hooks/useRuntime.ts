import { useCallback, useRef, useState } from "react";
import { api } from "../lib/api";
import { formatBackendError, missingRuntimeFor, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";

/** Opens the window that offers the runtime an emulator lacks; false when `error` is another one. */
export type AskForRuntime = (error: unknown, then?: () => void) => boolean;

/**
 * Microsoft's Visual C++ runtime, which an emulator may need: offered when it is missing, then what
 * waited for it (the game being started) goes on.
 */
export function useRuntime(lang: Lang, showToast: (msg: string) => void) {
  const [engine, setEngine] = useState<string | null>(null);
  const thenRef = useRef<(() => void) | undefined>(undefined);

  const askForRuntime = useCallback<AskForRuntime>((error, then) => {
    const missing = missingRuntimeFor(error);
    if (!missing) return false;
    thenRef.current = then;
    setEngine(missing);
    return true;
  }, []);

  const closeRuntime = useCallback(() => {
    sounds.back();
    setEngine(null);
  }, []);

  const installRuntime = useCallback(async () => {
    if (!engine) return;
    sounds.confirm();
    setEngine(null);
    try {
      // Its progress shows in the banner
      await api.installVcredist(engine);
      thenRef.current?.();
    } catch (e) {
      showToast(formatBackendError(lang, e));
    }
  }, [engine, lang, showToast]);

  return { runtimeEngine: engine, askForRuntime, closeRuntime, installRuntime };
}
