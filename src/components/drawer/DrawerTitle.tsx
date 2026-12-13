import React from "react";
import { X } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import type { GameEntry } from "../../types/mango";
import { ExperimentalPill } from "../ConsoleMark";

interface DrawerTitleProps {
  game: GameEntry;
  lang: Lang;
  onClose: () => void;
}

/** The game sheet's title row: console, versions, the game's name and the close button. */
export const DrawerTitle: React.FC<DrawerTitleProps> = ({
  game,
  lang,
  onClose,
}) => (
  <div className="flex items-start justify-between gap-3">
    <div className="min-w-0">
      <div className="flex items-center gap-2 mb-1.5">
        <span
          className="px-2.5 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider text-white"
          style={{ background: game.accent_color }}
        >
          {game.platform}
        </span>
        <ExperimentalPill lang={lang} platform={game.platform} />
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
);
