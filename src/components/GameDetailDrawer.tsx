import React, { useEffect, useRef, useState } from "react";
import {
  Archive,
  ExternalLink,
  FolderOpen,
  Hammer,
  Image as ImageIcon,
  MonitorUp,
  SlidersHorizontal,
  Trash2,
  Wrench,
  X,
} from "lucide-react";
import { api, formatPlaytime } from "../lib/api";
import { formatArgs, parseArgs } from "../lib/args";
import { isDeliberateConfirm } from "../lib/confirm";
import { useDialog } from "../lib/dialog";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { AdapterKind, GameEntry, UpdateInfo } from "../types/mango";
import { GameBackupsTab } from "./GameBackupsTab";
import { GameDiagnosticsTab } from "./GameDiagnosticsTab";
import { GameModsTab } from "./GameModsTab";
import { IniSettingsEditor } from "./IniSettingsEditor";
import { DrawerActions } from "./drawer/DrawerActions";
import { MissingFilesCard } from "./drawer/MissingFilesCard";

interface GameDetailDrawerProps {
  game: GameEntry;
  lang: Lang;
  running: boolean;
  updateInfo?: UpdateInfo;
  updating: boolean;
  onClose: () => void;
  onLaunch: () => void;
  onStop: () => void;
  onCheckUpdate: () => void;
  onRunUpdate: () => void;
  onOpenArtwork: () => void;
  onOpenPrepare: () => void;
  onReinstall: () => void;
  /** For an emulated game: its recomp in the catalog, when there is one. */
  recompName?: string;
  onOpenRecomp?: () => void;
  /** For an emulated game: how to quit it with the player's controller. */
  quitHint?: string;
  onCreateShortcut: () => void;
  onRemove: () => Promise<void> | void;
  onSaveMeta: (updated: GameEntry) => Promise<void> | void;
  onToggleGlobalGraphics: (enabled: boolean) => void;
  onOpenGlobalGraphics: () => void;
  onToast: (msg: string) => void;
}

function formatAdapterLabel(adapter: AdapterKind, lang: Lang): string {
  switch (adapter) {
    case "totk_recomp":
      return "TotK Recomp";
    case "dkb_recomp":
      return "DKB Recomp";
    case "longshot":
      return "Longshot";
    case "mkw_recomp":
      return "MKW Recomp";
    case "odyssey_recomp":
      return "Odyssey Recomp";
    case "las_recomp":
      return "LAS Recomp";
    case "recomp_manifest":
      return "Recomp Manifest";
    case "manual":
      return t(lang, "drawer.adapterManual");
    case "emulated":
      return `${t(lang, "tile.emulation")} · gopher64`;
    default:
      return String(adapter).replace(/_/g, " ");
  }
}

export const GameDetailDrawer: React.FC<GameDetailDrawerProps> = ({
  game,
  lang,
  running,
  updateInfo,
  updating,
  onClose,
  onLaunch,
  onStop,
  onCheckUpdate,
  onRunUpdate,
  onOpenArtwork,
  onOpenPrepare,
  onReinstall,
  recompName,
  onOpenRecomp,
  quitHint,
  onCreateShortcut,
  onRemove,
  onSaveMeta,
  onToggleGlobalGraphics,
  onOpenGlobalGraphics,
  onToast,
}) => {
  const asideRef = useRef<HTMLElement | null>(null);
  useDialog(asideRef);
  const emulated = game.adapter === "emulated";

  const [tab, setTab] = useState<
    "overview" | "ini" | "mods" | "saves" | "diag" | "paths"
  >("overview");
  const [editName, setEditName] = useState(game.name);
  const [editArgs, setEditArgs] = useState(() => formatArgs(game.launch_args));
  const [editRepo, setEditRepo] = useState(game.repo || "");
  const [editExe, setEditExe] = useState(game.exe_path);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const removeTimerRef = useRef<number | null>(null);
  // When the removal was armed: a double-click is not a confirmation
  const removeArmedAtRef = useRef(0);

  // Every library refresh (covers found, a scan...) brings new arrays: the typed values are
  // reset when the arguments' text changes, not their array
  const argsText = formatArgs(game.launch_args);
  useEffect(() => {
    setEditName(game.name);
    setEditArgs(argsText);
    setEditRepo(game.repo || "");
    setEditExe(game.exe_path);
    setConfirmRemove(false);
  }, [game.id, game.name, argsText, game.repo, game.exe_path]);

  useEffect(() => {
    return () => {
      if (removeTimerRef.current !== null) {
        window.clearTimeout(removeTimerRef.current);
      }
    };
  }, []);

  const handleSaveAdvanced = () => {
    const args = parseArgs(editArgs);
    sounds.confirm();
    onSaveMeta({
      ...game,
      name: editName.trim() || game.name,
      exe_path: editExe.trim() || game.exe_path,
      launch_args: args,
      repo: editRepo.trim() || null,
      manual: true,
    });
  };

  const handleRemoveClick = () => {
    if (!confirmRemove) {
      sounds.tick();
      removeArmedAtRef.current = Date.now();
      setConfirmRemove(true);
      if (removeTimerRef.current !== null) {
        window.clearTimeout(removeTimerRef.current);
      }
      removeTimerRef.current = window.setTimeout(() => {
        setConfirmRemove(false);
        removeTimerRef.current = null;
      }, 3500);
      return;
    }
    if (!isDeliberateConfirm(removeArmedAtRef.current)) return;
    setConfirmRemove(false);
    if (removeTimerRef.current !== null) {
      window.clearTimeout(removeTimerRef.current);
      removeTimerRef.current = null;
    }
    onRemove();
  };

  return (
    <div
      className="fixed inset-0 z-40 flex justify-end bg-black/50 backdrop-blur-[2px]"
      onClick={onClose}
    >
      <aside
        ref={asideRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="drawer-game-title"
        tabIndex={-1}
        className="w-full max-w-[460px] h-full flex flex-col shadow-2xl animate-fade-up"
        style={{
          background: "var(--bg-surface)",
          borderLeft: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header with subtle game accent gradient */}
        <div
          className="px-6 pt-5 pb-4 relative overflow-hidden shrink-0"
          style={{
            background: `linear-gradient(135deg, ${game.accent_color}28 0%, transparent 75%)`,
            borderBottom: "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <div className="flex items-center gap-2 mb-1.5">
                <span
                  className="px-2.5 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider text-white"
                  style={{ background: game.accent_color }}
                >
                  {game.platform}
                </span>
                {game.installed_version && (
                  <span
                    className="text-xs font-semibold tabular-nums"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    v{game.installed_version.replace(/^v/i, "")}
                  </span>
                )}
                {game.game_version && (
                  <span
                    className="text-xs tabular-nums"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {t(lang, "drawer.gameVer", { ver: game.game_version })}
                  </span>
                )}
              </div>
              <h2
                id="drawer-game-title"
                className="text-xl font-extrabold leading-tight tracking-tight"
              >
                {game.name}
              </h2>
            </div>
            <button
              type="button"
              onClick={onClose}
              title={t(lang, "common.close")}
              aria-label={t(lang, "common.close")}
              className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer shrink-0"
            >
              <X className="w-4 h-4" />
            </button>
          </div>

          {/* Primary Play / Prepare / Update buttons */}
          <DrawerActions
            game={game}
            lang={lang}
            running={running}
            updateInfo={updateInfo}
            updating={updating}
            onLaunch={onLaunch}
            onStop={onStop}
            onCheckUpdate={onCheckUpdate}
            onRunUpdate={onRunUpdate}
            onOpenPrepare={onOpenPrepare}
            onReinstall={onReinstall}
          />

          {/* Drawer Tabs */}
          <div className="flex flex-wrap gap-1 mt-4">
            {[
              { id: "overview", label: t(lang, "drawer.tabOverview") },
              { id: "ini", label: t(lang, "drawer.tabIni") },
              { id: "mods", label: t(lang, "drawer.tabMods") },
              { id: "saves", label: t(lang, "drawer.tabSaves") },
              { id: "diag", label: t(lang, "drawer.tabDiag") },
              { id: "paths", label: t(lang, "drawer.tabAdvanced") },
            ]
              // An emulated game has no .ini, mods or logs of its own
              .filter((tb) => !emulated || ["overview", "saves", "paths"].includes(tb.id))
              .map((tb) => (
              <button
                key={tb.id}
                onClick={() => {
                  sounds.tick();
                  setTab(
                    tb.id as
                      | "overview"
                      | "ini"
                      | "mods"
                      | "saves"
                      | "diag"
                      | "paths"
                  );
                }}
                className="px-3 py-1.5 rounded-full text-xs font-bold transition-all cursor-pointer"
                style={
                  tab === tb.id
                    ? { background: "var(--text-primary)", color: "var(--bg-canvas)" }
                    : { color: "var(--text-secondary)" }
                }
              >
                {tb.label}
              </button>
            ))}
          </div>
        </div>

        {/* Drawer Body */}
        <div className="p-6 overflow-y-auto mango-scroll flex-1 space-y-5">
          {tab === "overview" && (
            <>
              {recompName && onOpenRecomp && (
                <button
                  type="button"
                  onClick={onOpenRecomp}
                  className="w-full rounded-2xl p-4 flex items-center justify-between gap-3 text-left cursor-pointer hover:brightness-110 transition-all"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <span className="min-w-0">
                    <span
                      className="block text-[11px] font-semibold"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {t(lang, "drawer.recompAvailable")}
                    </span>
                    <span className="block text-sm font-bold truncate">{recompName}</span>
                  </span>
                  <span className="text-xs font-bold shrink-0 text-[var(--accent-text)]">
                    {t(lang, "drawer.seeInCatalog")}
                  </span>
                </button>
              )}

              {quitHint && (
                <p className="text-xs font-semibold px-1" style={{ color: "var(--text-muted)" }}>
                  {quitHint}
                </p>
              )}

              {game.missing_files && (
                <MissingFilesCard
                  game={game}
                  lang={lang}
                  busy={updating}
                  onReinstall={onReinstall}
                />
              )}

              {/* Prepare Wizard prompt when initial setup hasn't been completed yet */}
              {game.needs_prepare && game.prepare_program && !game.missing_files && (
                <div
                  className="rounded-2xl p-4 space-y-2.5"
                  style={{
                    background: "rgba(245, 158, 11, 0.12)",
                    border: "1px solid rgba(245, 158, 11, 0.35)",
                  }}
                >
                  <div className="flex items-center gap-2 text-xs font-extrabold text-[var(--warning)]">
                    <Hammer className="w-4 h-4 shrink-0" />
                    <span>{t(lang, "drawer.needsPrepareTitle")}</span>
                  </div>
                  <p
                    className="text-xs leading-relaxed"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {game.prepare_label || t(lang, "drawer.needsPrepareDesc")}
                  </p>
                  <button
                    onClick={onOpenPrepare}
                    className="w-full py-2 rounded-xl text-xs font-bold text-white cursor-pointer hover:brightness-110"
                    style={{
                      background: "var(--warning-gradient)",
                    }}
                  >
                    {t(lang, "drawer.openPrepareWizard")}
                  </button>
                </div>
              )}

              {/* Stats cards */}
              <div className="grid grid-cols-2 gap-3">
                <div
                  className="rounded-2xl p-3.5"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <div
                    className="text-[11px] font-semibold"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {t(lang, "drawer.playtime")}
                  </div>
                  <div className="text-lg font-extrabold mt-0.5 tabular-nums">
                    {formatPlaytime(game.playtime_seconds, lang)}
                  </div>
                </div>
                <div
                  className="rounded-2xl p-3.5"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <div
                    className="text-[11px] font-semibold"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {t(lang, "drawer.adapter")}
                  </div>
                  <div className="text-sm font-bold mt-1 truncate">
                    {formatAdapterLabel(game.adapter, lang)}
                  </div>
                </div>
              </div>

              {/* Update status card */}
              {updateInfo && (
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
              )}

              {/* Quick Actions */}
              <div className="space-y-2">
                <div
                  className="text-[11px] font-bold uppercase tracking-wider px-1"
                  style={{ color: "var(--text-muted)" }}
                >
                  {t(lang, "drawer.quickActions")}
                </div>

                <div className="grid grid-cols-2 gap-2.5">
                  <button
                    onClick={onOpenArtwork}
                    className="p-3 rounded-2xl text-xs font-semibold flex items-center gap-2.5 cursor-pointer hover:brightness-110 transition-all"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <ImageIcon className="w-4 h-4 text-[var(--accent-text)]" />
                    <span>{t(lang, "drawer.artwork")}</span>
                  </button>

                  <button
                    onClick={onCreateShortcut}
                    className="p-3 rounded-2xl text-xs font-semibold flex items-center gap-2.5 cursor-pointer hover:brightness-110 transition-all"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <MonitorUp className="w-4 h-4 text-[var(--info)]" />
                    <span>{t(lang, "drawer.shortcut")}</span>
                  </button>

                  <button
                    onClick={() =>
                      api
                        .openFolder(game.install_dir)
                        .catch((e) => onToast(formatBackendError(lang, e)))
                    }
                    className="p-3 rounded-2xl text-xs font-semibold flex items-center gap-2.5 cursor-pointer hover:brightness-110 transition-all"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <FolderOpen className="w-4 h-4 text-[var(--warning)]" />
                    <span>{t(lang, "drawer.gameFolder")}</span>
                  </button>

                  {game.saves_dir && (
                    <button
                      onClick={() => {
                        sounds.tick();
                        setTab("saves");
                      }}
                      className="p-3 rounded-2xl text-xs font-semibold flex items-center gap-2.5 cursor-pointer hover:brightness-110 transition-all"
                      style={{
                        background: "var(--bg-canvas)",
                        border: "1px solid var(--border-subtle)",
                      }}
                    >
                      <Archive className="w-4 h-4 text-[var(--success)]" />
                      <span>{t(lang, "drawer.saves")}</span>
                    </button>
                  )}

                  {game.mods_dir && (
                    <button
                      onClick={() => {
                        sounds.tick();
                        setTab("mods");
                      }}
                      className="p-3 rounded-2xl text-xs font-semibold flex items-center gap-2.5 cursor-pointer hover:brightness-110 transition-all"
                      style={{
                        background: "var(--bg-canvas)",
                        border: "1px solid var(--border-subtle)",
                      }}
                    >
                      <Wrench className="w-4 h-4 text-[var(--violet)]" />
                      <span>{t(lang, "drawer.mods")}</span>
                    </button>
                  )}

                  {game.ini_path && (
                    <button
                      onClick={() => setTab("ini")}
                      className="p-3 rounded-2xl text-xs font-semibold flex items-center gap-2.5 cursor-pointer hover:brightness-110 transition-all"
                      style={{
                        background: "var(--bg-canvas)",
                        border: "1px solid var(--border-subtle)",
                      }}
                    >
                      <SlidersHorizontal className="w-4 h-4 text-[var(--info)]" />
                      <span>{t(lang, "drawer.iniSettings")}</span>
                    </button>
                  )}
                </div>
              </div>
            </>
          )}

          {tab === "ini" && (
            <div className="space-y-4">
              {game.ini_path && (
                <div
                  className="rounded-2xl p-3.5 space-y-2"
                  style={{
                    background: game.use_global_graphics
                      ? "rgba(255, 107, 74, 0.08)"
                      : "var(--bg-canvas)",
                    border: game.use_global_graphics
                      ? "1px solid rgba(255, 107, 74, 0.3)"
                      : "1px solid var(--border-subtle)",
                  }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-bold">
                      {t(lang, "gfx.iniBannerTitle")}
                    </span>
                    <button
                      onClick={() => {
                        sounds.tick();
                        onToggleGlobalGraphics(!game.use_global_graphics);
                      }}
                      className="px-2.5 py-1 rounded-full text-[10px] font-extrabold uppercase tracking-wider cursor-pointer"
                      style={
                        game.use_global_graphics
                          ? {
                              background: "rgba(34, 197, 94, 0.16)",
                              color: "var(--success)",
                              border: "1px solid rgba(34, 197, 94, 0.35)",
                            }
                          : {
                              background: "var(--bg-surface)",
                              color: "var(--text-muted)",
                              border: "1px solid var(--border-strong)",
                            }
                      }
                    >
                      {game.use_global_graphics
                        ? t(lang, "gfx.globalOn")
                        : t(lang, "gfx.globalOff")}
                    </button>
                  </div>
                  <div
                    className="text-[11px] leading-snug"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {game.use_global_graphics
                      ? t(lang, "gfx.iniBannerOn")
                      : t(lang, "gfx.iniBannerOff")}
                  </div>
                  <button
                    onClick={() => {
                      sounds.tick();
                      onClose();
                      onOpenGlobalGraphics();
                    }}
                    className="text-[11px] font-bold text-[var(--info)] hover:underline cursor-pointer"
                  >
                    {t(lang, "gfx.openGlobal")}
                  </button>
                </div>
              )}
              <IniSettingsEditor game={game} lang={lang} />
            </div>
          )}

          {tab === "mods" && (
            <GameModsTab game={game} lang={lang} onToast={onToast} />
          )}

          {tab === "saves" && (
            <GameBackupsTab
              game={game}
              lang={lang}
              running={running}
              onToast={onToast}
            />
          )}

          {tab === "diag" && (
            <GameDiagnosticsTab game={game} lang={lang} onToast={onToast} />
          )}

          {tab === "paths" && (
            <div className="space-y-4">
              <div className="space-y-1.5">
                <label className="text-xs font-semibold">
                  {t(lang, "drawer.displayName")}
                </label>
                <input
                  value={editName}
                  onChange={(e) => setEditName(e.target.value)}
                  className="w-full px-3.5 py-2 rounded-xl text-sm outline-none"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                />
              </div>

              <div className="space-y-1.5">
                <label className="text-xs font-semibold">
                  {t(lang, "drawer.executable")}
                </label>
                <div className="flex gap-2">
                  <input
                    value={editExe}
                    onChange={(e) => setEditExe(e.target.value)}
                    className="flex-1 px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  />
                  <button
                    onClick={async () => {
                      const p = await api.pickFile(t(lang, "drawer.pickExe"), [
                        "exe",
                      ]);
                      if (p) setEditExe(p);
                    }}
                    className="px-3 py-2 rounded-xl text-xs font-semibold cursor-pointer"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-strong)",
                    }}
                  >
                    {t(lang, "drawer.browse")}
                  </button>
                </div>
              </div>

              <div className="space-y-1.5">
                <label className="text-xs font-semibold">
                  {t(lang, "drawer.launchArgs")}{" "}
                  <span
                    className="font-normal"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {t(lang, "drawer.launchArgsHint")}
                  </span>
                </label>
                <input
                  value={editArgs}
                  onChange={(e) => setEditArgs(e.target.value)}
                  placeholder="--play"
                  className="w-full px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                />
              </div>

              <div className="space-y-1.5">
                <label className="text-xs font-semibold">
                  {t(lang, "drawer.repoLabel")} (GitHub <code>owner/repo</code> /{" "}
                  <code>forgejo:host/owner/repo</code>)
                </label>
                <input
                  value={editRepo}
                  onChange={(e) => setEditRepo(e.target.value)}
                  placeholder="valentderah/totk-pc-recomp"
                  className="w-full px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                />
              </div>

              <button
                onClick={handleSaveAdvanced}
                className="w-full py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer"
                style={{
                  background:
                    "var(--accent-gradient)",
                }}
              >
                {t(lang, "drawer.saveChanges")}
              </button>

              {game.prepare_program && (
                <button
                  onClick={onOpenPrepare}
                  className="w-full py-2.5 rounded-2xl text-xs font-bold flex items-center justify-center gap-2 cursor-pointer hover:brightness-110"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-strong)",
                  }}
                >
                  <Hammer className="w-3.5 h-3.5 text-[var(--warning)]" />
                  <span>{t(lang, "drawer.rebuildBtn")}</span>
                </button>
              )}

              <div
                className="pt-4 mt-4 flex items-center justify-between"
                style={{ borderTop: "1px solid var(--border-subtle)" }}
              >
                <div className="text-xs" style={{ color: "var(--text-muted)" }}>
                  {t(lang, "drawer.removeDesc")}
                </div>
                <button
                  type="button"
                  onClick={handleRemoveClick}
                  className={`px-3.5 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all shrink-0 ${
                    confirmRemove
                      ? "bg-red-600 text-white"
                      : "text-[var(--danger)] bg-red-500/10 hover:bg-red-500/20"
                  }`}
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>
                    {confirmRemove
                      ? t(lang, "drawer.removeConfirm")
                      : t(lang, "drawer.removeBtn")}
                  </span>
                </button>
              </div>
            </div>
          )}
        </div>
      </aside>
    </div>
  );
};
