import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  Archive,
  Cloud,
  CloudDownload,
  CloudUpload,
  FolderOpen,
  History,
  Loader2,
  RotateCcw,
  Save,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { useConfirm } from "../hooks/useConfirm";
import { api, formatBytes } from "../lib/api";
import { isDeliberateConfirm } from "../lib/confirm";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameEntry, SaveBackupInfo, SaveSyncStatus } from "../types/mango";

interface GameBackupsTabProps {
  game: GameEntry;
  lang: Lang;
  running?: boolean;
  onToast: (msg: string) => void;
}

export const GameBackupsTab: React.FC<GameBackupsTabProps> = ({
  game,
  lang,
  running = false,
  onToast,
}) => {
  const [backups, setBackups] = useState<SaveBackupInfo[]>([]);
  const [syncStatus, setSyncStatus] = useState<SaveSyncStatus | null>(null);
  const [syncBusy, setSyncBusy] = useState<"push" | "pull" | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [label, setLabel] = useState("");
  const [confirmRestore, setConfirmRestore] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const reqSeqRef = useRef(0);
  const restoreTimerRef = useRef<number | null>(null);
  const deleteTimerRef = useRef<number | null>(null);
  // When the last confirmation was armed: a double-click is not a confirmation
  const armedAtRef = useRef(0);
  const { armed, press: pressPush } = useConfirm();
  const pushArmed = armed === "push";

  useEffect(() => {
    return () => {
      if (restoreTimerRef.current !== null) {
        window.clearTimeout(restoreTimerRef.current);
      }
      if (deleteTimerRef.current !== null) {
        window.clearTimeout(deleteTimerRef.current);
      }
    };
  }, []);

  const loadBackups = useCallback(async () => {
    const seq = ++reqSeqRef.current;
    setLoading(true);
    // The shared folder answers on its own: one that cannot be reached (a NAS turned off) takes
    // some 20 s to say so, and the backups of this PC do not wait for it
    void api
      .getSaveSyncStatus(game.id)
      .catch(() => null)
      .then((sync) => {
        if (seq === reqSeqRef.current) setSyncStatus(sync);
      });
    try {
      const list = await api.listSaveBackups(game.id);
      if (seq === reqSeqRef.current) setBackups(list);
    } catch (e) {
      if (seq === reqSeqRef.current) onToast(formatBackendError(lang, e));
    } finally {
      if (seq === reqSeqRef.current) setLoading(false);
    }
  }, [game.id, lang, onToast]);

  const handleSyncPush = async () => {
    sounds.confirm();
    setSyncBusy("push");
    try {
      const next = await api.pushSaveSync(game.id);
      setSyncStatus(next);
      onToast(t(lang, "saves.syncPushed"));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setSyncBusy(null);
    }
  };

  const handleSyncPull = async () => {
    if (running) {
      onToast(t(lang, "saves.runningBlocked"));
      return;
    }
    sounds.confirm();
    setSyncBusy("pull");
    try {
      const next = await api.pullSaveSync(game.id);
      setSyncStatus(next);
      onToast(t(lang, "saves.syncPulled"));
      await loadBackups();
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setSyncBusy(null);
    }
  };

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
    if (running) {
      onToast(t(lang, "saves.runningBlocked"));
      return;
    }
    if (confirmRestore !== b.id) {
      armedAtRef.current = Date.now();
      setConfirmRestore(b.id);
      if (restoreTimerRef.current !== null) {
        window.clearTimeout(restoreTimerRef.current);
      }
      restoreTimerRef.current = window.setTimeout(() => {
        setConfirmRestore((prev) => (prev === b.id ? null : prev));
        restoreTimerRef.current = null;
      }, 4000);
      return;
    }
    if (!isDeliberateConfirm(armedAtRef.current)) return;
    setConfirmRestore(null);
    if (restoreTimerRef.current !== null) {
      window.clearTimeout(restoreTimerRef.current);
      restoreTimerRef.current = null;
    }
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
    if (confirmDelete !== b.id) {
      sounds.tick();
      armedAtRef.current = Date.now();
      setConfirmDelete(b.id);
      if (deleteTimerRef.current !== null) {
        window.clearTimeout(deleteTimerRef.current);
      }
      deleteTimerRef.current = window.setTimeout(() => {
        setConfirmDelete((prev) => (prev === b.id ? null : prev));
        deleteTimerRef.current = null;
      }, 3500);
      return;
    }
    if (!isDeliberateConfirm(armedAtRef.current)) return;
    setConfirmDelete(null);
    if (deleteTimerRef.current !== null) {
      window.clearTimeout(deleteTimerRef.current);
      deleteTimerRef.current = null;
    }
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
        <ShieldCheck className="w-4 h-4 text-[var(--success)] shrink-0 mt-0.5" />
        <span>{t(lang, "saves.autoNote")}</span>
      </div>

      {/* BYO Shared Folder Save Sync card (shown when a sync folder is configured) */}
      {syncStatus?.configured && (
        <div
          data-save-sync-card="true"
          className="rounded-2xl p-3.5 space-y-2.5"
          style={{
            background: "var(--bg-canvas)",
            border: syncStatus.remote_newer
              ? "1px solid rgba(59, 130, 246, 0.5)"
              : "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex items-center justify-between gap-2">
            <span className="text-xs font-bold flex items-center gap-1.5">
              <Cloud className="w-4 h-4 text-[var(--info)]" />
              <span>{t(lang, "saves.syncTitle")}</span>
            </span>
            <span
              className="px-2 py-0.5 rounded-full text-[10px] font-bold"
              style={
                syncStatus.remote_newer
                  ? { background: "rgba(59, 130, 246, 0.16)", color: "var(--info)" }
                  : syncStatus.local_newer
                    ? { background: "rgba(245, 158, 11, 0.16)", color: "var(--warning)" }
                    : syncStatus.remote_exists
                      ? { background: "rgba(34, 197, 94, 0.16)", color: "var(--success)" }
                      : { background: "var(--bg-surface)", color: "var(--text-muted)" }
              }
            >
              {syncStatus.remote_newer
                ? t(lang, "saves.syncRemoteNewer")
                : syncStatus.local_newer
                  ? t(lang, "saves.syncLocalNewer")
                  : syncStatus.remote_exists
                    ? t(lang, "saves.syncUpToDate")
                    : t(lang, "saves.syncNoRemote")}
            </span>
          </div>
          {(syncStatus.remote_updated_at || syncStatus.local_updated_at) && (
            <div
              className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 text-[11px] tabular-nums"
              style={{ color: "var(--text-muted)" }}
            >
              {syncStatus.remote_exists && syncStatus.remote_updated_at && (
                <div>
                  <span className="font-semibold">{t(lang, "saves.syncRemoteLabel")}: </span>
                  {formatDate(syncStatus.remote_updated_at)} ·{" "}
                  {formatBytes(syncStatus.remote_size_bytes, lang)}
                </div>
              )}
              {syncStatus.local_updated_at && (
                <div>
                  <span className="font-semibold">{t(lang, "saves.syncLocalLabel")}: </span>
                  {formatDate(syncStatus.local_updated_at)}
                </div>
              )}
            </div>
          )}
          <div className="flex gap-2">
            <button
              type="button"
              disabled={syncBusy !== null || busy}
              onClick={() =>
                // A newer copy of another PC is replaced on a second press: none is kept
                syncStatus.remote_newer
                  ? pressPush("push", () => void handleSyncPush())
                  : void handleSyncPush()
              }
              className={`flex-1 py-1.5 px-3 rounded-xl text-xs font-bold flex items-center justify-center gap-1.5 cursor-pointer disabled:opacity-50 ${
                pushArmed ? "bg-red-600 text-white" : ""
              }`}
              style={
                pushArmed
                  ? undefined
                  : {
                      background: "var(--bg-surface)",
                      border: "1px solid var(--border-strong)",
                      color: "var(--text-primary)",
                    }
              }
            >
              {syncBusy === "push" ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <CloudUpload
                  className={`w-3.5 h-3.5 ${pushArmed ? "" : "text-[var(--info)]"}`}
                />
              )}
              <span>
                {pushArmed ? t(lang, "mods.deleteConfirm") : t(lang, "saves.syncPush")}
              </span>
            </button>
            <button
              type="button"
              disabled={syncBusy !== null || busy || running || !syncStatus.remote_exists}
              onClick={handleSyncPull}
              className="flex-1 py-1.5 px-3 rounded-xl text-xs font-bold flex items-center justify-center gap-1.5 cursor-pointer disabled:opacity-40"
              style={{
                background: syncStatus.remote_newer ? "var(--info-gradient)" : "var(--bg-surface)",
                border: syncStatus.remote_newer ? "none" : "1px solid var(--border-strong)",
                color: syncStatus.remote_newer ? "#fff" : "var(--text-primary)",
              }}
            >
              {syncBusy === "pull" ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <CloudDownload className="w-3.5 h-3.5" />
              )}
              <span>{t(lang, "saves.syncPull")}</span>
            </button>
          </div>
        </div>
      )}

      {running && (
        <div
          className="rounded-2xl px-3.5 py-2.5 text-[11px] font-semibold flex items-center gap-2"
          style={{
            background: "rgba(245, 158, 11, 0.12)",
            border: "1px solid rgba(245, 158, 11, 0.35)",
            color: "var(--warning)",
          }}
        >
          <AlertTriangle className="w-4 h-4 shrink-0" />
          <span>{t(lang, "saves.runningBlocked")}</span>
        </div>
      )}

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
            if (e.key === "Enter" && !e.repeat && !busy) handleCreate();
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
              background: "var(--success-gradient)",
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
            type="button"
            onClick={() =>
              api
                .openFolder(game.saves_dir!)
                .catch((e) => onToast(formatBackendError(lang, e)))
            }
            className="py-2 px-3 rounded-xl text-xs font-semibold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <FolderOpen className="w-3.5 h-3.5 text-[var(--success)]" />
            <span>{t(lang, "saves.openSaves")}</span>
          </button>

          <button
            type="button"
            onClick={() =>
              api
                .openBackupsFolder(game.id)
                .catch((e) => onToast(formatBackendError(lang, e)))
            }
            className="py-2 px-3 rounded-xl text-xs font-semibold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <History className="w-3.5 h-3.5 text-[var(--info)]" />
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
                            color: "var(--info)",
                          }
                        : {
                            background: "rgba(245, 158, 11, 0.16)",
                            color: "var(--warning)",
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
                  <span>{formatBytes(b.size_bytes, lang)}</span>
                </div>
              </div>

              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onClick={() => handleRestore(b)}
                  disabled={busy || running}
                  title={running ? t(lang, "saves.runningBlocked") : undefined}
                  className={`px-2.5 py-1.5 rounded-xl text-[11px] font-bold flex items-center gap-1 cursor-pointer transition-all disabled:opacity-40 ${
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
                  type="button"
                  onClick={() => handleDelete(b)}
                  disabled={busy}
                  className={`px-2 py-1.5 rounded-xl text-[10px] font-bold flex items-center gap-1 cursor-pointer transition-all ${
                    confirmDelete === b.id
                      ? "bg-red-600 text-white"
                      : "text-[var(--danger)] hover:bg-red-500/15"
                  }`}
                  title={t(lang, "drawer.removeBtn")}
                  aria-label={t(lang, "drawer.removeBtn")}
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  {confirmDelete === b.id && (
                    <span>{t(lang, "saves.deleteConfirm")}</span>
                  )}
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
