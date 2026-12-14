import React from "react";
import { AppWindow, ArrowUpCircle, Download, Hammer, Loader2, Play, Square } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import type { GameEntry, UpdateInfo } from "../../types/mango";

interface DrawerActionsProps {
  game: GameEntry;
  lang: Lang;
  running: boolean;
  updateInfo?: UpdateInfo;
  updating: boolean;
  onLaunch: () => void;
  onStop: () => void;
  onCheckUpdate: () => void;
  onRunUpdate: () => void;
  onOpenPrepare: () => void;
  onReinstall: () => void;
  /** Starts the game on its project's own screen, which Mango otherwise skips. */
  onOpenProjectScreen?: () => void;
}

/**
 * The game sheet's main buttons: play, stop or prepare the game, and update it. A game whose
 * files are missing is reinstalled instead, when Mango knows its repository.
 */
export const DrawerActions: React.FC<DrawerActionsProps> = ({
  game,
  lang,
  running,
  updateInfo,
  updating,
  onLaunch,
  onStop,
  onCheckUpdate,
  onRunUpdate,
  onOpenPrepare,
  onReinstall,
  onOpenProjectScreen,
}) => (
  <div className="flex items-center gap-2.5 mt-4">
    {running ? (
      <button
        onClick={onStop}
        className="flex-1 py-2.5 px-5 rounded-2xl text-sm font-bold text-white bg-red-600 hover:bg-red-700 flex items-center justify-center gap-2 cursor-pointer transition-all"
      >
        <Square className="w-4 h-4 fill-current" />
        <span>{t(lang, "drawer.stopGame")}</span>
      </button>
    ) : game.missing_files ? (
      <button
        onClick={onReinstall}
        disabled={updating || !game.repo}
        title={game.repo ? undefined : t(lang, "drawer.missingFilesNoRepo")}
        className="flex-1 py-2.5 px-5 rounded-2xl text-sm font-bold text-white flex items-center justify-center gap-2 cursor-pointer transition-all hover:brightness-110 shadow-md disabled:opacity-50 disabled:cursor-default"
        style={{
          background: "var(--info-gradient)",
        }}
      >
        {updating ? (
          <Loader2 className="w-4 h-4 animate-spin" />
        ) : (
          <Download className="w-4 h-4" />
        )}
        <span>
          {updating ? t(lang, "drawer.reinstalling") : t(lang, "drawer.reinstall")}
        </span>
      </button>
    ) : game.needs_prepare && game.prepare_program ? (
      <button
        onClick={onOpenPrepare}
        className="flex-1 py-2.5 px-5 rounded-2xl text-sm font-bold text-white flex items-center justify-center gap-2 cursor-pointer transition-all hover:brightness-110 shadow-md"
        style={{
          background: "var(--warning-gradient)",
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
          background: `linear-gradient(135deg, ${game.accent_color}, var(--accent-solid))`,
        }}
      >
        <Play className="w-4 h-4 fill-current" />
        <span>{t(lang, "drawer.launch")}</span>
      </button>
    )}

    {onOpenProjectScreen && !running && !game.missing_files && !(game.needs_prepare && game.prepare_program) && (
      <button
        onClick={onOpenProjectScreen}
        className="shrink-0 whitespace-nowrap py-2.5 px-4 rounded-2xl text-sm font-bold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-subtle)",
          color: "var(--text-primary)",
        }}
      >
        <AppWindow className="w-4 h-4" />
        <span>{t(lang, "drawer.projectScreen")}</span>
      </button>
    )}

    {game.repo && !game.missing_files && (
      <button
        onClick={updateInfo?.has_update ? onRunUpdate : onCheckUpdate}
        disabled={updating}
        className="shrink-0 whitespace-nowrap py-2.5 px-4 rounded-2xl text-sm font-bold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-50"
        style={
          updateInfo?.has_update
            ? { background: "var(--danger-solid)", color: "#fff" }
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
);
