import { useCallback, useEffect, useRef, useState } from "react";
import { onPickerAwaited } from "../lib/api";
import { t, type Lang } from "../lib/i18n";

const TOAST_DURATION_MS = 3600;

/** Ephemeral status banner above modals, also wired to the file-picker wait notice. */
export function useToast(lang: Lang) {
  const [toast, setToast] = useState<string | null>(null);
  const timerRef = useRef<number | null>(null);

  const showToast = useCallback((msg: string) => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
    }
    setToast(msg);
    timerRef.current = window.setTimeout(() => {
      setToast(null);
      timerRef.current = null;
    }, TOAST_DURATION_MS);
  }, []);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    onPickerAwaited(() => showToast(t(lang, "toast.pickerAwaited")));
  }, [lang, showToast]);

  return { toast, showToast };
}
