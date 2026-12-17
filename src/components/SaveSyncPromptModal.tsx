import React, { useRef } from "react";
import { CloudDownload, HardDrive, Loader2, Play, X } from "lucide-react";
import { formatBytes } from "../lib/api";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameEntry, SaveSyncStatus } from "../types/mango";

interface SaveSyncPromptModalProps {
  lang: Lang;
  game: GameEntry;
  status: SaveSyncStatus;
  busy: boolean;
  /** The saves go to the shared folder by themselves when a game ends: the copy there will be replaced. */
  autoSend?: boolean;
  onPullAndLaunch: () => void;
  onLaunchLocal: () => void;
  onCancel: () => void;
}

/** Pre-launch prompt shown when the shared Save Sync folder has a newer save than this device. */
export const SaveSyncPromptModal: React.FC<SaveSyncPromptModalProps> = ({
  lang,
  game,
  status,
  busy,
  autoSend = false,
  onPullAndLaunch,
  onLaunchLocal,
  onCancel,
}) => {
  const panelRef = useRef<HTMLDivElement | null>(null);
  useDialog(panelRef, {
    onBack: () => {
      if (!busy) {
        sounds.back();
        onCancel();
      }
      return true;
    },
  });

  const formatDate = (iso?: string | null) => {
    if (!iso) return t(lang, "saves.syncNoLocal");
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString(lang === "en" ? "en-US" : "fr-FR", {
      day: "2-digit",
      month: "short",
      year: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
      {...closeOnBackdrop(() => {
        if (!busy) onCancel();
      })}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="save-sync-prompt-title"
        data-save-sync-prompt="true"
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[460px] rounded-[28px] overflow-hidden shadow-2xl animate-fade-up"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
      >
        <div
          className="px-6 py-4 flex items-center justify-between gap-3"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-2.5 min-w-0">
            <div
              className="w-9 h-9 rounded-2xl flex items-center justify-center text-white shrink-0"
              style={{ background: "var(--info-gradient)" }}
            >
              <CloudDownload className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <h2
                id="save-sync-prompt-title"
                className="text-sm font-extrabold tracking-tight truncate"
              >
                {t(lang, "saves.syncPromptTitle")}
              </h2>
              <p className="text-[11px] truncate" style={{ color: "var(--text-muted)" }}>
                {game.name}
              </p>
            </div>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={() => {
              sounds.back();
              onCancel();
            }}
            aria-label={t(lang, "common.close")}
            className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer disabled:opacity-40"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-6 space-y-4">
          <p className="text-xs leading-relaxed" style={{ color: "var(--text-secondary)" }}>
            {t(lang, "saves.syncPromptDesc", { name: game.name })}
          </p>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <div
              className="rounded-2xl p-3 space-y-1"
              style={{
                background: "rgba(59, 130, 246, 0.1)",
                border: "1px solid rgba(59, 130, 246, 0.35)",
              }}
            >
              <div className="text-[11px] font-bold flex items-center gap-1.5 text-[var(--info)]">
                <CloudDownload className="w-3.5 h-3.5" />
                <span>{t(lang, "saves.syncRemoteLabel")}</span>
              </div>
              <div className="text-xs font-extrabold tabular-nums">
                {formatDate(status.remote_updated_at)}
              </div>
              {status.remote_size_bytes > 0 && (
                <div className="text-[10px] tabular-nums" style={{ color: "var(--text-muted)" }}>
                  {formatBytes(status.remote_size_bytes, lang)}
                </div>
              )}
            </div>

            <div
              className="rounded-2xl p-3 space-y-1"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div
                className="text-[11px] font-bold flex items-center gap-1.5"
                style={{ color: "var(--text-secondary)" }}
              >
                <HardDrive className="w-3.5 h-3.5" />
                <span>{t(lang, "saves.syncLocalLabel")}</span>
              </div>
              <div className="text-xs font-extrabold tabular-nums">
                {formatDate(status.local_updated_at)}
              </div>
            </div>
          </div>

          <div className="space-y-2 pt-1">
            <button
              type="button"
              disabled={busy}
              data-sync-pull-launch="true"
              onClick={onPullAndLaunch}
              className="w-full py-2.5 px-4 rounded-2xl text-xs font-bold text-white flex items-center justify-center gap-2 cursor-pointer hover:brightness-110 disabled:opacity-50"
              style={{ background: "var(--info-gradient)" }}
            >
              {busy ? (
                <Loader2 className="w-4 h-4 animate-spin" />
              ) : (
                <CloudDownload className="w-4 h-4" />
              )}
              <span>{t(lang, "saves.syncPullAndLaunch")}</span>
            </button>

            <div className="flex gap-2">
              <button
                type="button"
                disabled={busy}
                data-sync-keep-local="true"
                onClick={onLaunchLocal}
                className="flex-1 py-2 px-3 rounded-2xl text-xs font-bold flex items-center justify-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-strong)",
                  color: "var(--text-primary)",
                }}
              >
                <Play className="w-3.5 h-3.5" />
                <span>{t(lang, "saves.syncKeepLocal")}</span>
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => {
                  sounds.back();
                  onCancel();
                }}
                className="px-4 py-2 rounded-2xl text-xs font-bold cursor-pointer disabled:opacity-50"
                style={{
                  background: "var(--bg-canvas)",
                  color: "var(--text-secondary)",
                }}
              >
                {t(lang, "set.cancel")}
              </button>
            </div>
            {/* Kept here, then sent as it ends: the newer copy is replaced, which the player is told */}
            {autoSend && (
              <p
                data-sync-keep-note="true"
                className="text-[11px] text-center pt-1"
                style={{ color: "var(--text-muted)" }}
              >
                {t(lang, "saves.syncKeepLocalNote")}
              </p>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
