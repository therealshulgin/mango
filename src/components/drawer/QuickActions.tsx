import React from "react";
import {
  Archive,
  FolderOpen,
  Gamepad2,
  Image as ImageIcon,
  MonitorUp,
  SlidersHorizontal,
  Wrench,
} from "lucide-react";
import { api } from "../../lib/api";
import { formatBackendError, t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import type { GameEntry } from "../../types/mango";
import { type DrawerTab } from "./DrawerTabs";

interface QuickActionsProps {
  game: GameEntry;
  lang: Lang;
  onOpenArtwork: () => void;
  onCreateShortcut: () => void;
  onAddToSteam?: () => void;
  onToast: (msg: string) => void;
  setTab: React.Dispatch<React.SetStateAction<DrawerTab>>;
}

/**
 * The overview's shortcuts: covers, desktop shortcut, Steam shortcut and game folder, then the saves, mods and
 * .ini tabs when the game has them.
 */
export const QuickActions: React.FC<QuickActionsProps> = ({
  game,
  lang,
  onOpenArtwork,
  onCreateShortcut,
  onAddToSteam,
  onToast,
  setTab,
}) => {
  const isCemuPacks =
    game.adapter === "emulated" &&
    game.platform === "Wii U" &&
    Boolean(game.rom?.game_code);
  return (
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

      {onAddToSteam && (
        <button
          type="button"
          data-drawer-add-steam="true"
          onClick={onAddToSteam}
          className="p-3 rounded-2xl text-xs font-semibold flex items-center gap-2.5 cursor-pointer hover:brightness-110 transition-all"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <Gamepad2 className="w-4 h-4 text-[var(--info)]" />
          <span>{t(lang, "ctx.addToSteam")}</span>
        </button>
      )}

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

      {(game.mods_dir || isCemuPacks) && (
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
          <span>{t(lang, isCemuPacks ? "drawer.tabGraphicPacks" : "drawer.mods")}</span>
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
  );
};
