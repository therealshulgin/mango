import React, { useEffect, useRef } from "react";
import {
  ArrowUpCircle,
  Download,
  FolderOpen,
  Hammer,
  Image as ImageIcon,
  MonitorUp,
  Play,
  Plus,
  Settings,
  SlidersHorizontal,
  Square,
  Star,
} from "lucide-react";
import { GameTile } from "../GameTile";
import { useVirtualRow } from "../../hooks/useVirtualGrid";
import { type SettingsTab } from "../SettingsModal";
import { api, formatPlaytime } from "../../lib/api";
import { formatBackendError, t, type Lang } from "../../lib/i18n";
import { isExperimentalGame } from "../../lib/platforms";
import { sounds } from "../../lib/sounds";
import type { GameEntry, UpdateInfo } from "../../types/mango";

/** A tile and the space after it, and what comes before the first one: each tile has the same room, whatever its name. */
const TILE = 256;
const GAP = 20;
const START = 64;

interface CarouselViewProps {
  carouselRef: React.RefObject<HTMLDivElement | null>;
  visibleGames: GameEntry[];
  /** Changes with the filters, the search and the order. */
  listKey: string;
  tileRefs: React.RefObject<(HTMLDivElement | null)[]>;
  lang: Lang;
  selectedIdx: number;
  /** The game chosen, while `selectedIdx` hides its ring: the player on the page's controls. */
  chosenIdx: number;
  runningIds: Set<string>;
  updates: Record<string, UpdateInfo>;
  projectLabels: Map<string, string>;
  setSelectedIdx: React.Dispatch<React.SetStateAction<number>>;
  handleLaunch: (game: GameEntry) => Promise<void>;
  setDetailGameId: React.Dispatch<React.SetStateAction<string | null>>;
  onOpenContextMenu?: (game: GameEntry, x: number, y: number) => void;
  setAddOpen: React.Dispatch<React.SetStateAction<boolean>>;
  focusedGame: GameEntry;
  handleStop: (game: GameEntry) => Promise<void>;
  setPrepareGameId: React.Dispatch<React.SetStateAction<string | null>>;
  handleRunUpdate: (game: GameEntry) => Promise<boolean>;
  handleReinstall: (game: GameEntry) => Promise<void>;
  setArtworkGameId: React.Dispatch<React.SetStateAction<string | null>>;
  handleCreateShortcut: (game: GameEntry) => Promise<void>;
  handleToggleFavorite: (game: GameEntry) => Promise<void>;
  showToast: (msg: string) => void;
  setSettingsTab: React.Dispatch<React.SetStateAction<SettingsTab>>;
  setSettingsOpen: React.Dispatch<React.SetStateAction<boolean>>;
}

export const CarouselView: React.FC<CarouselViewProps> = ({
  carouselRef,
  visibleGames,
  listKey,
  tileRefs,
  lang,
  selectedIdx,
  chosenIdx,
  runningIds,
  updates,
  projectLabels,
  setSelectedIdx,
  handleLaunch,
  setDetailGameId,
  onOpenContextMenu,
  setAddOpen,
  focusedGame,
  handleStop,
  setPrepareGameId,
  handleRunUpdate,
  handleReinstall,
  setArtworkGameId,
  handleCreateShortcut,
  handleToggleFavorite,
  showToast,
  setSettingsTab,
  setSettingsOpen,
}) => {
  const row = useVirtualRow({ scrollRef: carouselRef, itemCount: visibleGames.length, pitch: TILE + GAP, start: START });
  const drawnRef = useRef(row);
  drawnRef.current = row;

  // Far from what is drawn ("At random", a filter, the end of the library), the tile chosen is not there for the page to
  // follow: it goes to it at once
  useEffect(() => {
    const { virtualized, startIndex, endIndex } = drawnRef.current;
    const scroller = carouselRef.current;
    if (!virtualized || !scroller || (chosenIdx >= startIndex && chosenIdx < endIndex)) return;
    const middle = START + chosenIdx * (TILE + GAP) + TILE / 2;
    scroller.scrollTo({ left: Math.max(0, middle - scroller.clientWidth / 2), behavior: "auto" });
  }, [chosenIdx, listKey, carouselRef]);

  const spacer = (width: number) =>
    width > 0 && <div aria-hidden="true" className="shrink-0" style={{ width: width - GAP }} />;

  return (
    <main className="flex-1 flex flex-col justify-center overflow-hidden relative z-10">
      {/* Switch 2 Horizontal Carousel */}
      <div
        ref={carouselRef}
        onWheel={(e) => {
          if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
            carouselRef.current?.scrollBy({
              left: e.deltaY * 1.4,
              behavior: "smooth",
            });
          }
        }}
        // Room below for the shadow of the tiles, which would be cut off, taken back from the dock
        className="flex items-center gap-5 overflow-x-auto no-scrollbar px-16 pb-14 -mb-10"
      >
        {spacer(row.topSpacerPx)}
        {visibleGames.slice(row.startIndex, row.endIndex).map((game, offset) => {
          const idx = row.startIndex + offset;
          return (
            <div
              key={game.id}
              ref={(el) => {
                tileRefs.current[idx] = el;
              }}
              className="shrink-0 flex justify-center"
              style={{ width: TILE }}
            >
              <GameTile
                game={game}
                lang={lang}
                focused={idx === selectedIdx}
                running={runningIds.has(game.id)}
                updateInfo={updates[game.id]}
                projectLabel={projectLabels.get(game.id)}
                size="carousel"
                onFocus={() => {
                  if (idx !== selectedIdx) {
                    sounds.tick();
                    setSelectedIdx(idx);
                  }
                }}
                onLaunch={() => handleLaunch(game)}
                onOpenDetails={() => {
                  setSelectedIdx(idx);
                  sounds.confirm();
                  setDetailGameId(game.id);
                }}
                onContextMenu={
                  onOpenContextMenu
                    ? (e) => {
                        setSelectedIdx(idx);
                        sounds.tick();
                        onOpenContextMenu(game, e.clientX, e.clientY);
                      }
                    : undefined
                }
              />
            </div>
          );
        })}
        {spacer(row.bottomSpacerPx)}

        {/* Switch-style end-of-row "Add Recomp" tile: the top bar has it for the controller */}
        <div className="flex flex-col items-center shrink-0 pt-10 pb-4 px-1">
          <div className="h-8 mb-2.5" />
          <button
            type="button"
            onClick={() => {
              sounds.confirm();
              setAddOpen(true);
            }}
            className="w-[180px] h-[180px] rounded-[26px] flex flex-col items-center justify-center gap-2.5 cursor-pointer transition-all hover:scale-105"
            style={{
              background: "var(--bg-surface)",
              border: "2px dashed var(--border-strong)",
              color: "var(--text-secondary)",
            }}
          >
            <Plus className="w-8 h-8" />
            <span className="text-xs font-bold">
              {t(lang, "home.addTile")}
            </span>
          </button>
        </div>
      </div>

      {/* Signature Switch 2 Circular Action Dock for focused game */}
      {focusedGame && (
        <div data-nav-menu="game" className="relative flex flex-col items-center mt-5 gap-3 animate-fade-up">
          <div className="flex items-center gap-3.5">
            {/* Play / Prepare / Stop hero pill */}
            {runningIds.has(focusedGame.id) ? (
              <button
                type="button"
                onClick={() => handleStop(focusedGame)}
                className="h-12 px-7 rounded-full text-sm font-extrabold text-white bg-red-600 hover:bg-red-700 flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105"
              >
                <Square className="w-4 h-4 fill-current" />
                <span>{t(lang, "home.stop")}</span>
              </button>
            ) : focusedGame.missing_files && focusedGame.repo ? (
              <button
                type="button"
                onClick={() => handleReinstall(focusedGame)}
                className="h-12 px-8 rounded-full text-sm font-extrabold text-white flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105 hover:brightness-110"
                style={{
                  background: "var(--info-gradient)",
                }}
              >
                <Download className="w-4 h-4" />
                <span>{t(lang, "drawer.reinstall")}</span>
              </button>
            ) : focusedGame.needs_prepare &&
              focusedGame.prepare_program &&
              !focusedGame.missing_files ? (
              <button
                type="button"
                onClick={() => {
                  sounds.confirm();
                  setPrepareGameId(focusedGame.id);
                }}
                className="h-12 px-8 rounded-full text-sm font-extrabold text-white flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105 hover:brightness-110"
                style={{
                  background: "var(--warning-gradient)",
                }}
              >
                <Hammer className="w-4 h-4" />
                <span>{t(lang, "drawer.prepare")}</span>
              </button>
            ) : (
              <button
                type="button"
                onClick={() => handleLaunch(focusedGame)}
                className="h-12 px-8 rounded-full text-sm font-extrabold text-white flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105 hover:brightness-110"
                style={{
                  background: `linear-gradient(135deg, ${focusedGame.accent_color}, var(--accent-solid))`,
                }}
              >
                <Play className="w-4 h-4 fill-current" />
                <span>{t(lang, "home.play")}</span>
              </button>
            )}

            {/* Switch circular icon buttons */}
            {[
              {
                key: "options",
                icon: SlidersHorizontal,
                label: t(lang, "home.dockOptions"),
                color: "var(--info)",
                onClick: () => {
                  sounds.confirm();
                  setDetailGameId(focusedGame.id);
                },
              },
              {
                key: "favorite",
                icon: Star,
                filled: Boolean(focusedGame.favorite),
                pressed: Boolean(focusedGame.favorite),
                label: t(
                  lang,
                  focusedGame.favorite ? "home.dockFavoriteRemove" : "home.dockFavoriteAdd"
                ),
                color: focusedGame.favorite ? "#FBBF24" : "var(--text-secondary)",
                onClick: () => handleToggleFavorite(focusedGame),
              },
              {
                key: "updates",
                icon: ArrowUpCircle,
                label: updates[focusedGame.id]?.has_update
                  ? t(lang, "home.dockUpdateVer", {
                      ver: updates[focusedGame.id].latest_version,
                    })
                  : t(lang, "home.dockUpdates"),
                color: updates[focusedGame.id]?.has_update
                  ? "var(--danger)"
                  : "var(--success)",
                badge: updates[focusedGame.id]?.has_update,
                onClick: () => {
                  if (updates[focusedGame.id]?.has_update) {
                    handleRunUpdate(focusedGame);
                  } else {
                    sounds.confirm();
                    setDetailGameId(focusedGame.id);
                  }
                },
              },
              {
                key: "artwork",
                icon: ImageIcon,
                label: t(lang, "home.dockArtwork"),
                color: "var(--warning)",
                onClick: () => {
                  sounds.confirm();
                  setArtworkGameId(focusedGame.id);
                },
              },
              {
                key: "shortcut",
                icon: MonitorUp,
                label: t(lang, "home.dockShortcut"),
                color: "var(--violet)",
                onClick: () => handleCreateShortcut(focusedGame),
              },
              {
                key: "folder",
                icon: FolderOpen,
                label: t(lang, "home.dockFolder"),
                color: "var(--text-secondary)",
                onClick: () =>
                  api
                    .openFolder(focusedGame.install_dir)
                    .catch((e) => showToast(formatBackendError(lang, e))),
              },
              {
                key: "settings",
                icon: Settings,
                label: t(lang, "home.dockSettings"),
                color: "var(--text-secondary)",
                onClick: () => {
                  sounds.confirm();
                  setSettingsTab("general");
                  setSettingsOpen(true);
                },
              },
            ].map((btn) => {
              const Icon = btn.icon;
              return (
                <button
                  type="button"
                  key={btn.key}
                  data-dock-action={btn.key}
                  aria-pressed={btn.pressed}
                  onClick={btn.onClick}
                  title={btn.label}
                  aria-label={btn.label}
                  data-nav-label={btn.label}
                  data-nav-label-above=""
                  className="relative w-12 h-12 rounded-full flex items-center justify-center cursor-pointer transition-all hover:scale-110 hover:-translate-y-0.5 shadow-md"
                  style={{
                    background: "var(--bg-surface)",
                    border: "1px solid var(--border-strong)",
                    color: btn.color,
                  }}
                >
                  <Icon className={`w-5 h-5 ${btn.filled ? "fill-current" : ""}`} />
                  {btn.badge && (
                    <span className="absolute -top-0.5 -right-0.5 w-3.5 h-3.5 rounded-full bg-[var(--danger-solid)] border-2 border-[var(--bg-canvas)]" />
                  )}
                </button>
              );
            })}
          </div>

          <div
            className="text-xs font-medium flex items-center gap-2"
            style={{ color: "var(--text-muted)" }}
          >
            <span>{focusedGame.platform}</span>
            {isExperimentalGame(focusedGame) && (
              <>
                <span>·</span>
                <span>{t(lang, "console.experimental")}</span>
              </>
            )}
            {focusedGame.installed_version && (
              <>
                <span>·</span>
                <span className="tabular-nums">
                  v{focusedGame.installed_version.replace(/^v/i, "")}
                </span>
              </>
            )}
            <span>·</span>
            <span className="tabular-nums">
              {formatPlaytime(focusedGame.playtime_seconds, lang)}
            </span>
          </div>
        </div>
      )}
    </main>
  );
};
