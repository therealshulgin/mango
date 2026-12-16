import React from "react";
import { ArrowUpDown, Layers, Star } from "lucide-react";
import { t, type Lang, type TranslationKey } from "../lib/i18n";
import { nextSortMode, type LibrarySortMode } from "../lib/librarySort";
import { sounds } from "../lib/sounds";
import type { GameCollection } from "../types/mango";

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
  collections: GameCollection[];
  activeCollectionId: string | null;
  onSelectCollection: (id: string | null) => void;
  onOpenCollections: () => void;
}

/** Compact, gamepad-friendly Favorites, Sort, and Switch-style Groups controls. */
export const LibraryToolbar: React.FC<LibraryToolbarProps> = ({
  lang,
  favoritesOnly,
  favoriteCount,
  onToggleFavoritesOnly,
  sortMode,
  onChangeSortMode,
  collections,
  activeCollectionId,
  onSelectCollection,
  onOpenCollections,
}) => {
  const sortLabel = t(lang, SORT_LABELS[sortMode]);
  const nextMode = nextSortMode(sortMode);
  const sortTitle = t(lang, "lib.sortCycleHint", {
    current: sortLabel,
    next: t(lang, SORT_LABELS[nextMode]),
  });

  return (
    <div className="flex flex-wrap items-center justify-center gap-1.5">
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

      {collections.map((col) => {
        const active = activeCollectionId === col.id;
        return (
          <button
            key={col.id}
            type="button"
            data-collection-pill={col.id}
            aria-pressed={active}
            onClick={() => {
              sounds.tick();
              onSelectCollection(active ? null : col.id);
            }}
            className="px-3 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all flex items-center gap-1.5"
            style={
              active
                ? {
                    background: `${col.color}2e`,
                    color: "var(--text-primary)",
                    border: `1px solid ${col.color}`,
                  }
                : {
                    background: "var(--bg-surface)",
                    color: "var(--text-secondary)",
                    border: "1px solid var(--border-subtle)",
                  }
            }
          >
            <span
              className="w-2 h-2 rounded-full shrink-0"
              style={{ background: col.color }}
            />
            <span className="max-w-[120px] truncate">{col.name}</span>
            <span className="tabular-nums text-[10px]" style={{ opacity: active ? 0.9 : 0.6 }}>
              {col.game_ids.length}
            </span>
          </button>
        );
      })}

      <button
        type="button"
        data-open-collections="true"
        onClick={() => {
          sounds.confirm();
          onOpenCollections();
        }}
        title={t(lang, "col.manage")}
        aria-label={t(lang, "col.manage")}
        className="px-2.5 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all flex items-center gap-1"
        style={{
          background: "var(--bg-surface)",
          color: "var(--text-secondary)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <Layers className="w-3 h-3" />
        <span>{t(lang, "col.drawerTitle")}</span>
      </button>
    </div>
  );
};
