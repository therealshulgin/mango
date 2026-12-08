import React, { useCallback, useEffect, useState } from "react";
import {
  Archive,
  FolderOpen,
  History,
  Loader2,
  RotateCcw,
  Save,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { api, formatBytes } from "../lib/api";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameEntry, SaveBackupInfo } from "../types/mango";

interface GameBackupsTabProps {
  game: GameEntry;
  lang: Lang;
  onToast: (msg: string) => void;
}

export const GameBackupsTab: React.FC<GameBackupsTabProps> = ({
  game,
  lang,
  onToast,
}) => {
  const [backups, setBackups] = useState<SaveBackupInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [label, setLabel] = useState("");
  const [confirmRestore, setConfirmRestore] = useState<string | null>(null);

  const loadBackups = useCallback(async () => {
    setLoading(true);
    try {
      const list = await api.listSaveBackups(game.id);
      setBackups(list);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setLoading(false);
    }
  }, [game.id, lang, onToast]);

  useEffect(() => {
    loadBackups();
  }, [loadBackups]);

  const handleCreate = async () => {
    setBusy(true);
    try {
      const created = await api.createSaveBackup(game.id, label.trim() || null);
      setLabel("");
      sounds.confirm();
      onToast(t(lang, "saves.created", { file: created.filename }));
      await loadBackups();
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusy(false);
    }
  };

  const handleRestore = async (b: SaveBackupInfo) => {
    if (confirmRestore !== b.id) {
      setConfirmRestore(b.id);
      setTimeout(() => {
        setConfirmRestore((prev) => (prev === b.id ? null : prev));
      }, 4000);
      return;
    }
    setConfirmRestore(null);
    setBusy(true);
    try {
      const next = await api.restoreSaveBackup(game.id, b.path);
      setBackups(next);
      sounds.confirm();
      onToast(t(lang, "saves.restored"));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (b: SaveBackupInfo) => {
    sounds.back();
    setBusy(true);
    try {
      const next = await api.deleteSaveBackup(game.id, b.path);
      setBackups(next);
      onToast(t(lang, "saves.deleted"));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusy(false);
    }
  };

  const formatDate = (iso: string) => {
    if (!iso) return "";
    try {
      return new Date(iso).toLocaleString(lang === "en" ? "en-US" : "fr-FR", {
        day: "2-digit",
        month: "short",
        year: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      });
    } catch {
      return iso;
    }
  };

  if (!game.saves_dir) {
    return (
      <div
        className="rounded-2xl p-5 text-center space-y-2"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <Archive className="w-7 h-7 mx-auto opacity-40" />
        <div className="text-xs font-semibold" style={{ color: "var(--text-secondary)" }}>
          {t(lang, "saves.noDir")}
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      {/* Auto-backup reassurance banner */}
      <div
        className="rounded-2xl px-3.5 py-2.5 text-[11px] leading-relaxed flex items-start gap-2"
        style={{
          background: "rgba(34, 197, 139, 0.09)",
          border: "1px solid rgba(34, 197, 139, 0.25)",
          color: "var(--text-secondary)",
        }}
      >
        <ShieldCheck className="w-4 h-4 text-[#22C58B] shrink-0 mt-0.5" />
        <span>{t(lang, "saves.autoNote")}</span>
      </div>

      {/* Create snapshot box */}
      <div
        className="rounded-2xl p-3.5 space-y-2.5"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <input
          value={label}
          onChange={(e) => setLabel(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !busy) handleCreate();
          }}
          placeholder={t(lang, "saves.labelPlaceholder")}
          className="w-full px-3 py-2 rounded-xl text-xs outline-none"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
          }}
        />
        <div className="flex flex-wrap gap-2">
          <button
            onClick={handleCreate}
            disabled={busy}
            className="flex-1 py-2 px-3 rounded-xl text-xs font-bold text-white flex items-center justify-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
            style={{
              background: "linear-gradient(135deg, #22C58B, #0EA5E9)",
            }}
          >
            {busy ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Save className="w-3.5 h-3.5" />
            )}
            <span>
              {busy ? t(lang, "saves.creating") : t(lang, "saves.createBtn")}
            </span>
          </button>

          <button
            onClick={() => api.openFolder(game.saves_dir!)}
            className="py-2 px-3 rounded-xl text-xs font-semibold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <FolderOpen className="w-3.5 h-3.5 text-emerald-400" />
            <span>{t(lang, "saves.openSaves")}</span>
          </button>

          <button
            onClick={() => api.openBackupsFolder(game.id)}
            className="py-2 px-3 rounded-xl text-xs font-semibold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <History className="w-3.5 h-3.5 text-[#38BDF8]" />
            <span>{t(lang, "saves.openBackups")}</span>
          </button>
        </div>
      </div>

      {/* Backups List */}
      {loading && backups.length === 0 ? (
        <div className="flex items-center justify-center py-8 gap-2 text-xs opacity-70">
          <Loader2 className="w-4 h-4 animate-spin" />
          <span>{t(lang, "saves.title")}...</span>
        </div>
      ) : backups.length === 0 ? (
        <div
          className="rounded-2xl p-6 text-center space-y-1.5"
          style={{
            background: "var(--bg-canvas)",
            border: "1px dashed var(--border-strong)",
          }}
        >
          <Archive className="w-7 h-7 mx-auto opacity-40" />
          <div className="text-sm font-bold">{t(lang, "saves.emptyTitle")}</div>
          <p className="text-xs" style={{ color: "var(--text-muted)" }}>
            {t(lang, "saves.emptyDesc")}
          </p>
        </div>
      ) : (
        <div className="space-y-2">
          {backups.map((b) => (
            <div
              key={b.id}
              className="rounded-2xl p-3 flex items-center justify-between gap-2.5"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span
                    className="px-2 py-0.5 rounded-full text-[9px] font-extrabold uppercase tracking-wider shrink-0"
                    style={
                      b.auto_created
                        ? {
                            background: "rgba(56, 189, 248, 0.16)",
                            color: "#38BDF8",
                          }
                        : {
                            background: "rgba(245, 158, 11, 0.16)",
                            color: "#FBBF24",
                          }
                    }
                  >
                    {b.auto_created
                      ? t(lang, "saves.badgeAuto")
                      : t(lang, "saves.badgeManual")}
                  </span>
                  <span className="text-xs font-bold truncate" title={b.filename}>
                    {b.label}
                  </span>
                </div>
                <div
                  className="text-[11px] tabular-nums flex items-center gap-2 mt-1"
                  style={{ color: "var(--text-muted)" }}
                >
                  <span>{formatDate(b.created_at)}</span>
                  <span>·</span>
                  <span>{formatBytes(b.size_bytes)}</span>
                </div>
              </div>

              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  onClick={() => handleRestore(b)}
                  disabled={busy}
                  className={`px-2.5 py-1.5 rounded-xl text-[11px] font-bold flex items-center gap-1 cursor-pointer transition-all ${
                    confirmRestore === b.id
                      ? "bg-amber-500 text-black"
                      : "hover:brightness-110"
                  }`}
                  style={
                    confirmRestore === b.id
                      ? undefined
                      : {
                          background: "var(--bg-surface)",
                          border: "1px solid var(--border-strong)",
                        }
                  }
                >
                  <RotateCcw className="w-3 h-3" />
                  <span>
                    {confirmRestore === b.id
                      ? t(lang, "saves.confirmRestore")
                      : t(lang, "saves.restore")}
                  </span>
                </button>

                <button
                  onClick={() => handleDelete(b)}
                  disabled={busy}
                  className="p-1.5 rounded-xl text-red-400 hover:bg-red-500/15 cursor-pointer"
                  title={t(lang, "drawer.removeBtn")}
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
