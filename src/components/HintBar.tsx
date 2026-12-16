import React from "react";
import type { PersistConfig } from "../hooks/useSettingsActions";
import { padLetters } from "../lib/gamepad";
import { t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameEntry, MangoConfig } from "../types/mango";
import type { MainTab } from "./TopBar";

interface HintBarProps {
  lang: Lang;
  /** The keys do not do the same thing in the library and in the catalog. */
  activeTab: MainTab;
  shownGames: GameEntry[];
  config: MangoConfig;
  /** The controller plugged in, whose letters the hints show. */
  padName: string | null;
  unpreparedCount: number;
  persistConfig: PersistConfig;
}

export const HintBar: React.FC<HintBarProps> = ({
  lang,
  activeTab,
  shownGames,
  config,
  padName,
  unpreparedCount,
  persistConfig,
}) => {
  const keys = padLetters(config.controller_layout, padName, config.controller_glyphs);
  const emulatedCount = shownGames.filter((g) => g.adapter === "emulated").length;
  const inCatalog = activeTab === "catalog";
  return (
  <footer
    className="px-7 py-2.5 flex items-center justify-between text-xs shrink-0 z-20"
    style={{
      background: "var(--bg-glass)",
      borderTop: "1px solid var(--border-subtle)",
      color: "var(--text-secondary)",
    }}
  >
    <div className="flex items-center gap-3 font-semibold">
      <span>
        {t(lang, "footer.summary", {
          games: shownGames.filter((g) => g.adapter !== "emulated").length,
          dirs: config.scan_dirs.length,
        })}
        {emulatedCount > 0 &&
          ` · ${t(lang, "footer.emulated", { count: emulatedCount })}`}
      </span>
      {unpreparedCount > 0 && (
        <button
          type="button"
          onClick={() => {
            sounds.tick();
            persistConfig({
              ...config,
              show_unprepared: !config.show_unprepared,
            });
          }}
          className="px-2.5 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all hover:brightness-110"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            color: config.show_unprepared
              ? "var(--text-muted)"
              : "var(--warning)",
          }}
        >
          {config.show_unprepared
            ? t(lang, "footer.hideUnpreparedToggle", {
                count: unpreparedCount,
              })
            : `${t(lang, "footer.unpreparedHidden", {
                count: unpreparedCount,
              })} · ${t(lang, "footer.showUnpreparedToggle")}`}
        </button>
      )}
    </div>

    <div className="flex items-center gap-4 text-[11px] font-semibold">
      <span className="flex items-center gap-1.5">
        <kbd
          className="px-1.5 py-0.5 rounded-full font-bold"
          style={{ background: "var(--kbd-bg)" }}
        >
          {t(lang, "footer.keyEnter", { button: keys.confirm })}
        </kbd>
        {t(lang, inCatalog ? "footer.choose" : "footer.launch")}
      </span>
      <span className="flex items-center gap-1.5">
        <kbd
          className="px-1.5 py-0.5 rounded-full font-bold"
          style={{ background: "var(--kbd-bg)" }}
        >
          {t(lang, inCatalog ? "footer.keyDetails" : "footer.keyOptions", {
            button: keys.details,
          })}
        </kbd>
        {t(lang, inCatalog ? "footer.details" : "footer.options")}
      </span>
      {!inCatalog && (
        <span className="hidden min-[1140px]:flex items-center gap-1.5">
          <kbd
            className="px-1.5 py-0.5 rounded-full font-bold"
            style={{ background: "var(--kbd-bg)" }}
          >
            {t(lang, "footer.keyFavorite", { button: keys.update })}
          </kbd>
          {t(lang, "footer.favorite")}
        </span>
      )}
      <span className="flex items-center gap-1.5">
        <kbd
          data-hint-shoulders={keys.style}
          className="px-1.5 py-0.5 rounded-full font-bold"
          style={{ background: "var(--kbd-bg)" }}
        >
          {keys.prevTab} / {keys.nextTab}
        </kbd>
        {t(lang, inCatalog ? "footer.library" : "footer.catalog")}
      </span>
      <span className="flex items-center gap-1.5">
        <kbd
          className="px-1.5 py-0.5 rounded-full font-bold"
          style={{ background: "var(--kbd-bg)" }}
        >
          ← → ↑ ↓
        </kbd>
        {t(lang, "footer.navigate")}
      </span>
    </div>
  </footer>
  );
};
