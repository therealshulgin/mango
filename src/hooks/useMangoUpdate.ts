import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import type { MangoUpdate } from "../types/mango";

/** Where a player gets the new version when Mango may not replace its own binary. */
const RELEASE_PAGE = "https://github.com/therealshulgin/mango/releases/latest";

/**
 * Mango's own update, looked for once at start. With the setting on, a newer version is put in
 * place at once and starts at the next launch; otherwise the top bar offers it.
 */
export function useMangoUpdate(
  configLoaded: boolean,
  auto: boolean,
  offlineMode: boolean,
  lang: Lang,
  showToast: (msg: string) => void
) {
  const [update, setUpdate] = useState<MangoUpdate | null>(null);
  const [busy, setBusy] = useState(false);
  const checked = useRef(false);

  const install = useCallback(
    async (quiet: boolean) => {
      setBusy(true);
      try {
        setUpdate(await api.installMangoUpdate());
      } catch (e) {
        if (!quiet) {
          showToast(t(lang, "toast.mangoUpdateFailed", { err: formatBackendError(lang, e) }));
        }
      } finally {
        setBusy(false);
      }
    },
    [lang, showToast]
  );

  useEffect(() => {
    if (!configLoaded || offlineMode || checked.current) return;
    checked.current = true;
    api
      .checkMangoUpdate()
      .then((found) => {
        setUpdate(found);
        if (found && auto && found.can_install && !found.ready) void install(true);
      })
      .catch(() => {});
  }, [configLoaded, offlineMode, auto, install]);

  const onClick = useCallback(() => {
    if (!update || busy) return;
    if (update.ready) {
      api.restartMango().catch((e) => showToast(formatBackendError(lang, e)));
    } else if (update.can_install) {
      void install(false);
    } else {
      api.openExternalUrl(RELEASE_PAGE).catch(() => {});
    }
  }, [update, busy, install, lang, showToast]);

  return { update, busy, onClick };
}
