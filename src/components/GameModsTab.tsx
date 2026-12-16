import React, { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  ArrowDown,
  ArrowUp,
  FolderOpen,
  FolderPlus,
  Loader2,
  PackagePlus,
  RefreshCw,
  Trash2,
  Upload,
  Wrench,
} from "lucide-react";
import { api, formatBytes } from "../lib/api";
import { isDeliberateConfirm } from "../lib/confirm";
import { topDialog } from "../lib/dialog";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameEntry, ModListResponse } from "../types/mango";

interface GameModsTabProps {
  game: GameEntry;
  lang: Lang;
  onToast: (msg: string) => void;
}

export const GameModsTab: React.FC<GameModsTabProps> = ({
  game,
  lang,
  onToast,
}) => {
  const [data, setData] = useState<ModListResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const reqSeqRef = useRef(0);
  const deleteTimerRef = useRef<number | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const busyRef = useRef(busy);
  busyRef.current = busy;
  const hasModsDirRef = useRef(Boolean(data?.mods_dir));
  hasModsDirRef.current = Boolean(data?.mods_dir);
  // When the deletion was armed: a double-click is not a confirmation
  const armedAtRef = useRef(0);

  useEffect(() => {
    return () => {
      if (deleteTimerRef.current !== null) {
        window.clearTimeout(deleteTimerRef.current);
      }
    };
  }, []);

  const loadMods = useCallback(async () => {
    const seq = ++reqSeqRef.current;
    setLoading(true);
    try {
      const res = await api.listGameMods(game.id);
      if (seq === reqSeqRef.current) setData(res);
    } catch (e) {
      if (seq === reqSeqRef.current) onToast(formatBackendError(lang, e));
    } finally {
      if (seq === reqSeqRef.current) setLoading(false);
    }
  }, [game.id, lang, onToast]);

  useEffect(() => {
    loadMods();
  }, [loadMods]);

  // Native Tauri drag-and-drop: drop a .zip archive or mod folder straight onto the Mods tab
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const canAcceptDrop = () =>
      !disposed &&
      !busyRef.current &&
      hasModsDirRef.current &&
      Boolean(rootRef.current && topDialog()?.contains(rootRef.current));

    getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (disposed) return;
        const payload = event.payload;
        if (payload.type === "over" || payload.type === "enter") {
          if (canAcceptDrop()) setDragging(true);
        } else if (payload.type === "leave") {
          setDragging(false);
        } else if (payload.type === "drop") {
          setDragging(false);
          if (!canAcceptDrop()) return;
          const paths = payload.paths ?? [];
          if (paths.length === 0) return;
          busyRef.current = true;
          setBusy(true);
          try {
            let latest: ModListResponse | null = null;
            for (const p of paths) {
              if (disposed) break;
              latest = await api.installModFromPath(game.id, p);
            }
            if (!disposed) {
              if (latest) setData(latest);
              sounds.confirm();
              onToast(t(lang, "mods.installed"));
            }
          } catch (e) {
            if (!disposed) onToast(formatBackendError(lang, e));
          } finally {
            busyRef.current = false;
            if (!disposed) setBusy(false);
          }
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [game.id, lang, onToast]);

  const handleToggle = async (modName: string, nextEnabled: boolean) => {
    sounds.tick();
    setBusy(true);
    try {
      const res = await api.setModEnabled(game.id, modName, nextEnabled);
      setData(res);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusy(false);
    }
  };

  const handleMove = async (index: number, delta: -1 | 1) => {
    if (!data) return;
    const target = index + delta;
    if (target < 0 || target >= data.mods.length) return;
    const names = data.mods.map((m) => m.name);
    const [moved] = names.splice(index, 1);
    names.splice(target, 0, moved);
    sounds.tick();
    setBusy(true);
    try {
      const res = await api.reorderGameMods(game.id, names);
      setData(res);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusy(false);
    }
  };

  const handleInstallZip = async () => {
    const file = await api.pickFile(t(lang, "mods.pickZip"), ["zip"]);
    if (!file) return;
    setBusy(true);
    try {
      const res = await api.installModFromPath(game.id, file);
      setData(res);
      sounds.confirm();
      onToast(t(lang, "mods.installed"));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusy(false);
    }
  };

  const handleInstallFolder = async () => {
    const dir = await api.pickFolder(t(lang, "mods.pickFolder"));
    if (!dir) return;
    setBusy(true);
    try {
      const res = await api.installModFromPath(game.id, dir);
      setData(res);
      sounds.confirm();
      onToast(t(lang, "mods.installed"));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (modName: string) => {
    if (confirmDelete !== modName) {
      armedAtRef.current = Date.now();
      setConfirmDelete(modName);
      if (deleteTimerRef.current !== null) {
        window.clearTimeout(deleteTimerRef.current);
      }
      deleteTimerRef.current = window.setTimeout(() => {
        setConfirmDelete((prev) => (prev === modName ? null : prev));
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
      const res = await api.deleteGameMod(game.id, modName);
      setData(res);
      onToast(t(lang, "mods.deleted", { name: modName }));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusy(false);
    }
  };

  if (loading && !data) {
    return (
      <div className="flex items-center justify-center py-12 gap-2 text-xs opacity-70">
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>{t(lang, "mods.title")}...</span>
      </div>
    );
  }

  if (!data?.mods_dir) {
    return (
      <div
        className="rounded-2xl p-5 text-center space-y-2"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <Wrench className="w-7 h-7 mx-auto opacity-40" />
        <div className="text-xs font-semibold" style={{ color: "var(--text-secondary)" }}>
          {t(lang, "mods.noDir")}
        </div>
      </div>
    );
  }

  const modeHint = data.uses_ini_order
    ? t(lang, "mods.modeIni")
    : game.adapter === "emulated"
      ? game.platform === "Switch" || game.platform === "Switch 2"
        ? t(lang, "mods.modeSwitch")
        : game.platform === "Wii" || game.platform === "GameCube"
          ? t(lang, "mods.modeDolphin")
          : game.platform === "Wii U"
            ? t(lang, "mods.modeCemu")
            : t(lang, "mods.modeFolder")
      : t(lang, "mods.modeFolder");

  return (
    <div
      ref={rootRef}
      className="space-y-4 rounded-2xl transition-all"
      style={
        dragging
          ? {
              outline: "2px dashed var(--accent-solid)",
              outlineOffset: "4px",
              background: "rgba(255, 107, 74, 0.06)",
            }
          : undefined
      }
    >
      {/* Mode info strip */}
      <div
        className="rounded-2xl px-3.5 py-2.5 text-[11px] flex items-center justify-between gap-2"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
          color: "var(--text-secondary)",
        }}
      >
        <span>{modeHint}</span>
        <button
          onClick={loadMods}
          disabled={loading || busy}
          className="p-1 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer shrink-0"
          title={t(lang, "diag.refresh")}
        >
          <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
        </button>
      </div>

      {dragging && (
        <div
          className="rounded-2xl px-3.5 py-2.5 text-xs font-bold flex items-center justify-center gap-2"
          style={{
            background: "rgba(255, 107, 74, 0.14)",
            color: "var(--accent-text)",
          }}
        >
          <Upload className="w-4 h-4" />
          <span>{t(lang, "mods.dropHere")}</span>
        </div>
      )}

      {/* Action buttons */}
      <div className="flex flex-wrap gap-2">
        <button
          onClick={handleInstallZip}
          disabled={busy}
          className="flex-1 py-2 px-3 rounded-2xl text-xs font-bold text-white flex items-center justify-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
          style={{
            background: "var(--accent-gradient)",
          }}
        >
          {busy ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin" />
          ) : (
            <PackagePlus className="w-3.5 h-3.5" />
          )}
          <span>{t(lang, "mods.installZip")}</span>
        </button>

        <button
          onClick={handleInstallFolder}
          disabled={busy}
          className="py-2 px-3 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-strong)",
          }}
        >
          <FolderPlus className="w-3.5 h-3.5 text-[var(--info)]" />
          <span>{t(lang, "mods.installFolder")}</span>
        </button>

        <button
          type="button"
          onClick={() =>
            api
              .openFolder(data.mods_dir!)
              .catch((e) => onToast(formatBackendError(lang, e)))
          }
          className="py-2 px-3 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
          title={data.mods_dir}
        >
          <FolderOpen className="w-3.5 h-3.5 text-[var(--warning)]" />
          <span>{t(lang, "mods.openFolder")}</span>
        </button>
      </div>

      {/* Mod List */}
      {data.mods.length === 0 ? (
        <div
          className="rounded-2xl p-6 text-center space-y-1.5"
          style={{
            background: "var(--bg-canvas)",
            border: "1px dashed var(--border-strong)",
          }}
        >
          <Wrench className="w-7 h-7 mx-auto opacity-40" />
          <div className="text-sm font-bold">{t(lang, "mods.emptyTitle")}</div>
          <p className="text-xs" style={{ color: "var(--text-muted)" }}>
            {t(lang, "mods.emptyDesc")}
          </p>
        </div>
      ) : (
        <div className="space-y-2">
          {data.mods.map((mod, idx) => (
            <div
              key={mod.id}
              className="rounded-2xl p-3 flex items-center gap-2.5 transition-all"
              style={{
                background: "var(--bg-canvas)",
                border: mod.enabled
                  ? "1px solid rgba(34, 197, 94, 0.3)"
                  : "1px solid var(--border-subtle)",
                opacity: mod.enabled ? 1 : 0.65,
              }}
            >
              {/* Priority badge + reorder buttons (INI-ordered games) */}
              {data.uses_ini_order && (
                <div className="flex flex-col items-center gap-0.5 shrink-0">
                  <button
                    onClick={() => handleMove(idx, -1)}
                    disabled={busy || idx === 0}
                    title={t(lang, "mods.moveUp")}
                    className="p-0.5 rounded hover:bg-[var(--hover-bg)] disabled:opacity-20 cursor-pointer"
                  >
                    <ArrowUp className="w-3 h-3" />
                  </button>
                  <span
                    className="text-[10px] font-mono font-bold tabular-nums"
                    style={{ color: "var(--text-muted)" }}
                  >
                    #{mod.priority}
                  </span>
                  <button
                    onClick={() => handleMove(idx, 1)}
                    disabled={busy || idx === data.mods.length - 1}
                    title={t(lang, "mods.moveDown")}
                    className="p-0.5 rounded hover:bg-[var(--hover-bg)] disabled:opacity-20 cursor-pointer"
                  >
                    <ArrowDown className="w-3 h-3" />
                  </button>
                </div>
              )}

              {/* Mod metadata */}
              <div className="min-w-0 flex-1">
                <div className="text-xs font-bold truncate" title={mod.name}>
                  {mod.name}
                </div>
                <div
                  className="text-[11px] tabular-nums flex items-center gap-2 mt-0.5"
                  style={{ color: "var(--text-muted)" }}
                >
                  <span>{t(lang, "mods.filesCount", { count: mod.file_count })}</span>
                  <span>·</span>
                  <span>{formatBytes(mod.size_bytes, lang)}</span>
                </div>
              </div>

              {/* Enable/Disable Switch */}
              <button
                type="button"
                role="switch"
                aria-checked={mod.enabled}
                aria-label={t(lang, "mods.toggle", { name: mod.name })}
                onClick={() => handleToggle(mod.name, !mod.enabled)}
                disabled={busy}
                className="w-10 h-6 rounded-full p-0.5 transition-colors cursor-pointer shrink-0 flex items-center"
                style={{
                  background: mod.enabled
                    ? "var(--success-solid)"
                    : "var(--bg-surface)",
                  border: "1px solid var(--border-strong)",
                  justifyContent: mod.enabled ? "flex-end" : "flex-start",
                }}
              >
                <span className="w-4 h-4 rounded-full bg-white shadow-sm block" />
              </button>

              {/* Delete button (2-click confirm) */}
              <button
                onClick={() => handleDelete(mod.name)}
                disabled={busy}
                className={`px-2 py-1.5 rounded-xl text-[10px] font-bold flex items-center gap-1 cursor-pointer transition-all shrink-0 ${
                  confirmDelete === mod.name
                    ? "bg-red-600 text-white"
                    : "text-[var(--danger)] hover:bg-red-500/15"
                }`}
                title={t(lang, "drawer.removeBtn")}
              >
                <Trash2 className="w-3.5 h-3.5" />
                {confirmDelete === mod.name && (
                  <span>{t(lang, "mods.deleteConfirm")}</span>
                )}
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
