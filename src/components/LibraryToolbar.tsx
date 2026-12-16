import React from "react";
import { ArrowUpDown, Dices, Flag, Layers, Star } from "lucide-react";
import { sanitizeCollectionColor } from "../lib/collections";
import { t, type Lang, type TranslationKey } from "../lib/i18n";
import { nextSortMode, type LibrarySortMode } from "../lib/librarySort";
import {
  nextStatusFilter,
  STATUS_COLORS,
  type StatusFilterValue,
} from "../lib/libraryStatus";
import { sounds } from "../lib/sounds";
import type { GameCollection } from "../types/mango";

const SORT_LABELS: Record<LibrarySortMode, TranslationKey> = {
  default: "lib.sortDefault",
  recent: "lib.sortRecent",
  playtime: "lib.sortPlaytime",
  title: "lib.sortTitle",
};

const STATUS_FILTER_LABELS: Record<StatusFilterValue, TranslationKey> = {
  all: "status.all",
  backlog: "status.backlog",
  playing: "status.playing",
  completed: "status.completed",
  mastered: "status.mastered",
};

interface LibraryToolbarProps {
  lang: Lang;
  favoritesOnly: boolean;
  favoriteCount: number;
  onToggleFavoritesOnly: () => void;
  sortMode: LibrarySortMode;
  onChangeSortMode: (mode: LibrarySortMode) => void;
  statusFilter: StatusFilterValue;
  showStatusFilter: boolean;
  onChangeStatusFilter: (next: StatusFilterValue) => void;
  collections: GameCollection[];
  collectionCounts?: Record<string, number>;
  activeCollectionId: string | null;
  onSelectCollection: (id: string | null) => void;
  onOpenCollections: () => void;
  canPickRandom: boolean;
  onPickRandom: () => void;
}

/** Compact, gamepad-friendly Favorites, Sort, and Switch-style Groups controls. */
export const LibraryToolbar: React.FC<LibraryToolbarProps> = ({
  lang,
  favoritesOnly,
  favoriteCount,
  onToggleFavoritesOnly,
  sortMode,
  onChangeSortMode,
  statusFilter,
  showStatusFilter,
  onChangeStatusFilter,
  collections,
  collectionCounts,
  activeCollectionId,
  onSelectCollection,
  onOpenCollections,
  canPickRandom,
  onPickRandom,
}) => {
  const sortLabel = t(lang, SORT_LABELS[sortMode]);
  const nextMode = nextSortMode(sortMode);
  const sortTitle = t(lang, "lib.sortCycleHint", {
    current: sortLabel,
    next: t(lang, SORT_LABELS[nextMode]),
  });
  const nextStatus = nextStatusFilter(statusFilter);
  const statusAccent = statusFilter === "all" ? null : STATUS_COLORS[statusFilter];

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

      {(showStatusFilter || statusFilter !== "all") && (
        <button
          type="button"
          data-library-status-filter={statusFilter}
          onClick={() => {
            sounds.tick();
            onChangeStatusFilter(nextStatus);
          }}
          title={t(lang, "status.filterHint")}
          className="px-3 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all flex items-center gap-1.5"
          style={
            statusAccent
              ? {
                  background: `${statusAccent}2b`,
                  color: "var(--text-primary)",
                  border: `1px solid ${statusAccent}`,
                }
              : {
                  background: "var(--bg-surface)",
                  color: "var(--text-secondary)",
                  border: "1px solid var(--border-subtle)",
                }
          }
        >
          <Flag className="w-3 h-3" style={statusAccent ? { color: statusAccent } : undefined} />
          <span>{t(lang, STATUS_FILTER_LABELS[statusFilter])}</span>
        </button>
      )}

      {collections.map((col) => {
        const active = activeCollectionId === col.id;
        const safeColor = sanitizeCollectionColor(col.color);
        const count = collectionCounts ? (collectionCounts[col.id] ?? 0) : col.game_ids.length;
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
                    background: `${safeColor}2e`,
                    color: "var(--text-primary)",
                    border: `1px solid ${safeColor}`,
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
              style={{ background: safeColor }}
            />
            <span className="max-w-[120px] truncate">{col.name}</span>
            <span className="tabular-nums text-[10px]" style={{ opacity: active ? 0.9 : 0.6 }}>
              {count}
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

      {canPickRandom && (
        <button
          type="button"
          data-library-random="true"
          onClick={() => {
            sounds.confirm();
            onPickRandom();
          }}
          title={t(lang, "lib.randomHint")}
          aria-label={t(lang, "lib.random")}
          className="px-2.5 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all flex items-center gap-1 hover:brightness-110"
          style={{
            background: "var(--bg-surface)",
            color: "var(--text-secondary)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <Dices className="w-3 h-3 text-[var(--accent-text)]" />
          <span>{t(lang, "lib.random")}</span>
        </button>
      )}
    </div>
  );
};
