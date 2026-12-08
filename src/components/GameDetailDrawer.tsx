import React, { useState } from "react";
import {
  Archive,
  ArrowUpCircle,
  ExternalLink,
  FolderOpen,
  Hammer,
  Image as ImageIcon,
  Loader2,
  MonitorUp,
  Play,
  SlidersHorizontal,
  Square,
  Trash2,
  Wrench,
  X,
} from "lucide-react";
import { api, formatPlaytime } from "../lib/api";
import { t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameEntry, UpdateInfo } from "../types/mango";
import { GameBackupsTab } from "./GameBackupsTab";
import { GameDiagnosticsTab } from "./GameDiagnosticsTab";
import { GameModsTab } from "./GameModsTab";
import { IniSettingsEditor } from "./IniSettingsEditor";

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
  onCreateShortcut: () => void;
  onRemove: () => void;
  onSaveMeta: (updated: GameEntry) => void;
  onToggleGlobalGraphics: (enabled: boolean) => void;
  onOpenGlobalGraphics: () => void;
  onToast: (msg: string) => void;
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
  onCreateShortcut,
  onRemove,
  onSaveMeta,
  onToggleGlobalGraphics,
  onOpenGlobalGraphics,
  onToast,
}) => {
  const [tab, setTab] = useState<
    "overview" | "ini" | "mods" | "saves" | "diag" | "paths"
  >("overview");
  const [editName, setEditName] = useState(game.name);
  const [editArgs, setEditArgs] = useState(game.launch_args.join(" "));
  const [editRepo, setEditRepo] = useState(game.repo || "");
  const [editExe, setEditExe] = useState(game.exe_path);

  const handleSaveAdvanced = () => {
    const args = editArgs
      .trim()
      .split(/\s+/)
      .filter(Boolean);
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

  return (
    <div
      className="fixed inset-0 z-40 flex justify-end bg-black/50 backdrop-blur-[2px]"
      onClick={onClose}
    >
      <aside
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
              <h2 className="text-xl font-extrabold leading-tight tracking-tight">
                {game.name}
              </h2>
            </div>
            <button
              onClick={onClose}
              className="p-2 rounded-full hover:bg-white/10 cursor-pointer shrink-0"
            >
              <X className="w-4 h-4" />
            </button>
          </div>

          {/* Primary Play / Prepare / Update buttons */}
          <div className="flex items-center gap-2.5 mt-4">
            {running ? (
              <button
                onClick={onStop}
                className="flex-1 py-2.5 px-5 rounded-2xl text-sm font-bold text-white bg-red-500 hover:bg-red-600 flex items-center justify-center gap-2 cursor-pointer transition-all"
              >
                <Square className="w-4 h-4 fill-current" />
                <span>{t(lang, "drawer.stopGame")}</span>
              </button>
            ) : game.needs_prepare && game.prepare_program ? (
              <button
                onClick={onOpenPrepare}
                className="flex-1 py-2.5 px-5 rounded-2xl text-sm font-bold text-white flex items-center justify-center gap-2 cursor-pointer transition-all hover:brightness-110 shadow-md"
                style={{
                  background: "linear-gradient(135deg, #F59E0B, #FF5442)",
                }}
              >
                <Hammer className="w-4 h-4" />
                <span>{t(lang, "drawer.prepare")}</span>
              </button>
            ) : (
              <button
                onClick={onLaunch}
                className="flex-1 py-2.5 px-5 rounded-2xl text-sm font-bold text-white flex items-center justify-center gap-2 cursor-pointer transition-all hover:brightness-110 shadow-md"
                style={{
                  background: `linear-gradient(135deg, ${game.accent_color}, #FF6B4A)`,
                }}
              >
                <Play className="w-4 h-4 fill-current" />
                <span>{t(lang, "drawer.launch")}</span>
              </button>
            )}

            {game.repo && (
              <button
                onClick={updateInfo?.has_update ? onRunUpdate : onCheckUpdate}
                disabled={updating}
                className="py-2.5 px-4 rounded-2xl text-sm font-bold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-50"
                style={
                  updateInfo?.has_update
                    ? { background: "#FF5442", color: "#fff" }
                    : {
                        background: "var(--bg-canvas)",
                        border: "1px solid var(--border-strong)",
                        color: "var(--text-primary)",
                      }
                }
              >
                {updating ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <ArrowUpCircle className="w-4 h-4" />
                )}
                <span>
                  {updating
                    ? t(lang, "drawer.updating")
                    : updateInfo?.has_update
                      ? t(lang, "drawer.updateTo", {
                          ver: updateInfo.latest_version,
                        })
                      : t(lang, "drawer.checkUpdate")}
                </span>
              </button>
            )}
          </div>

          {/* Drawer Tabs */}
          <div className="flex flex-wrap gap-1 mt-4">
            {[
              { id: "overview", label: t(lang, "drawer.tabOverview") },
              { id: "ini", label: t(lang, "drawer.tabIni") },
              { id: "mods", label: t(lang, "drawer.tabMods") },
              { id: "saves", label: t(lang, "drawer.tabSaves") },
              { id: "diag", label: t(lang, "drawer.tabDiag") },
              { id: "paths", label: t(lang, "drawer.tabAdvanced") },
            ].map((tb) => (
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
              {/* Prepare Wizard prompt when initial setup hasn't been completed yet */}
              {game.needs_prepare && game.prepare_program && (
                <div
                  className="rounded-2xl p-4 space-y-2.5"
                  style={{
                    background: "rgba(245, 158, 11, 0.12)",
                    border: "1px solid rgba(245, 158, 11, 0.35)",
                  }}
                >
                  <div className="flex items-center gap-2 text-xs font-extrabold text-amber-300">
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
                      background: "linear-gradient(135deg, #F59E0B, #FF5442)",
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
                    {game.adapter.replace("_", " ")}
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
                      onClick={() => api.openExternalUrl(updateInfo.release_url)}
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
                      className="w-full py-2 rounded-xl text-xs font-bold text-white bg-[#FF5442] hover:brightness-110 cursor-pointer disabled:opacity-50"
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
                    <ImageIcon className="w-4 h-4 text-[#FF6B4A]" />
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
                    <MonitorUp className="w-4 h-4 text-[#38BDF8]" />
                    <span>{t(lang, "drawer.shortcut")}</span>
                  </button>

                  <button
                    onClick={() => api.openFolder(game.install_dir)}
                    className="p-3 rounded-2xl text-xs font-semibold flex items-center gap-2.5 cursor-pointer hover:brightness-110 transition-all"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <FolderOpen className="w-4 h-4 text-amber-400" />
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
                      <Archive className="w-4 h-4 text-emerald-400" />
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
                      <Wrench className="w-4 h-4 text-purple-400" />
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
                      <SlidersHorizontal className="w-4 h-4 text-cyan-400" />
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
                              color: "#4ADE80",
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
                    className="text-[11px] font-bold text-[#38BDF8] hover:underline cursor-pointer"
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
            <GameBackupsTab game={game} lang={lang} onToast={onToast} />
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
                  {t(lang, "drawer.launchArgs")} (ex: <code>--play</code>)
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
                    "linear-gradient(135deg, var(--accent-primary), #FF8E3C)",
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
                  <Hammer className="w-3.5 h-3.5 text-amber-400" />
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
                  onClick={onRemove}
                  className="px-3.5 py-1.5 rounded-xl text-xs font-bold text-red-400 bg-red-500/10 hover:bg-red-500/20 flex items-center gap-1.5 cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>{t(lang, "drawer.removeBtn")}</span>
                </button>
              </div>
            </div>
          )}
        </div>
      </aside>
    </div>
  );
};
