import React from "react";
import { t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import type { GameEntry } from "../../types/mango";
import { IniSettingsEditor } from "../IniSettingsEditor";

interface IniTabProps {
  game: GameEntry;
  lang: Lang;
  onClose: () => void;
  onToggleGlobalGraphics: (enabled: boolean) => void;
  onOpenGlobalGraphics: () => void;
}

/** The .ini tab: whether the global graphics settings apply to the game, then its .ini editor. */
export const IniTab: React.FC<IniTabProps> = ({
  game,
  lang,
  onClose,
  onToggleGlobalGraphics,
  onOpenGlobalGraphics,
}) => (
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
            type="button"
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
          type="button"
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
);
