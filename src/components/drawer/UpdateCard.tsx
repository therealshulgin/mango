import React from "react";
import { ExternalLink } from "lucide-react";
import { api } from "../../lib/api";
import { formatBackendError, t, type Lang } from "../../lib/i18n";
import type { UpdateInfo } from "../../types/mango";

interface UpdateCardProps {
  lang: Lang;
  updateInfo: UpdateInfo;
  updating: boolean;
  onRunUpdate: () => void;
  onToast: (msg: string) => void;
}

/** The last update check: the latest version, its release notes and the update to run. */
export const UpdateCard: React.FC<UpdateCardProps> = ({
  lang,
  updateInfo,
  updating,
  onRunUpdate,
  onToast,
}) => (
  <div
    className="rounded-2xl p-4 space-y-2"
    style={{
      background: updateInfo.has_update
        ? "rgba(255, 84, 66, 0.12)"
        : "rgba(34, 197, 94, 0.10)",
      border: updateInfo.has_update
        ? "1px solid rgba(255, 84, 66, 0.3)"
        : "1px solid rgba(34, 197, 94, 0.25)",
    }}
  >
    <div className="flex items-center justify-between">
      <span className="text-xs font-bold">
        {updateInfo.has_update
          ? t(lang, "drawer.newVersion", {
              ver: updateInfo.latest_version,
            })
          : t(lang, "drawer.upToDateVer", {
              ver: updateInfo.latest_version,
            })}
      </span>
      <button
        onClick={() =>
          api
            .openExternalUrl(updateInfo.release_url)
            .catch((e) => onToast(formatBackendError(lang, e)))
        }
        className="text-xs flex items-center gap-1 opacity-80 hover:opacity-100 cursor-pointer"
      >
        <span>{t(lang, "drawer.releaseNotes")}</span>
        <ExternalLink className="w-3 h-3" />
      </button>
    </div>
    {updateInfo.has_update && (
      <button
        onClick={onRunUpdate}
        disabled={updating}
        className="w-full py-2 rounded-xl text-xs font-bold text-white bg-[var(--danger-solid)] hover:brightness-110 cursor-pointer disabled:opacity-50"
      >
        {t(lang, "drawer.runPipeline")}
      </button>
    )}
  </div>
);
