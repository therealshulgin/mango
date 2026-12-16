import React from "react";
import { ArrowUpDown, Star } from "lucide-react";
import { t, type Lang, type TranslationKey } from "../lib/i18n";
import { nextSortMode, type LibrarySortMode } from "../lib/librarySort";
import { sounds } from "../lib/sounds";

const SORT_LABELS: Record<LibrarySortMode, TranslationKey> = {
  default: "lib.sortDefault",
  recent: "lib.sortRecent",
  playtime: "lib.sortPlaytime",
  title: "lib.sortTitle",
};

interface LibraryToolbarProps {
  lang: Lang;
  favoritesOnly: boolean;
  favoriteCount: number;
  onToggleFavoritesOnly: () => void;
  sortMode: LibrarySortMode;
  onChangeSortMode: (mode: LibrarySortMode) => void;
}

/** Compact, gamepad-friendly Favorites filter pill and Sort cycle button inside the library bar. */
export const LibraryToolbar: React.FC<LibraryToolbarProps> = ({
  lang,
  favoritesOnly,
  favoriteCount,
  onToggleFavoritesOnly,
  sortMode,
  onChangeSortMode,
}) => {
  const sortLabel = t(lang, SORT_LABELS[sortMode]);
  const nextMode = nextSortMode(sortMode);
  const sortTitle = t(lang, "lib.sortCycleHint", {
    current: sortLabel,
    next: t(lang, SORT_LABELS[nextMode]),
  });

  return (
    <div className="flex items-center gap-1.5">
      <button
        type="button"
        data-library-favorites-filter="true"
        aria-pressed={favoritesOnly}
        onClick={() => {
          sounds.tick();
          onToggleFavoritesOnly();
        }}
        title={t(lang, "lib.favoritesFilter")}
        className="px-3 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all flex items-center gap-1.5"
        style={
          favoritesOnly
            ? {
                background: "rgba(245, 158, 11, 0.2)",
                color: "var(--warning)",
                border: "1px solid rgba(245, 158, 11, 0.55)",
              }
            : {
                background: "var(--bg-surface)",
                color: "var(--text-secondary)",
                border: "1px solid var(--border-subtle)",
              }
        }
      >
        <Star className={`w-3 h-3 ${favoritesOnly ? "fill-current" : ""}`} />
        <span>{t(lang, "lib.favorites")}</span>
        <span
          className="tabular-nums text-[10px]"
          style={{ opacity: favoritesOnly ? 0.95 : 0.65 }}
        >
          {favoriteCount}
        </span>
      </button>

      <button
        type="button"
        data-library-sort={sortMode}
        onClick={() => {
          sounds.tick();
          onChangeSortMode(nextMode);
        }}
        title={sortTitle}
        aria-label={sortTitle}
        className="px-3 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all flex items-center gap-1.5"
        style={
          sortMode !== "default"
            ? {
                background: "var(--bg-surface-hover)",
                color: "var(--text-primary)",
                border: "1px solid var(--border-strong)",
              }
            : {
                background: "var(--bg-surface)",
                color: "var(--text-secondary)",
                border: "1px solid var(--border-subtle)",
              }
        }
      >
        <ArrowUpDown className="w-3 h-3" />
        <span>{t(lang, "lib.sortPrefix", { mode: sortLabel })}</span>
      </button>
    </div>
  );
};
