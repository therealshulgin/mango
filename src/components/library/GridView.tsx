import React, { useEffect, useRef } from "react";
import { useVirtualGrid } from "../../hooks/useVirtualGrid";
import { GameTile } from "../GameTile";
import { type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import type { GameEntry, UpdateInfo } from "../../types/mango";

interface GridViewProps {
  gridRef: React.RefObject<HTMLDivElement | null>;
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
}

export const GridView: React.FC<GridViewProps> = ({
  gridRef,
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
}) => {
  const mainRef = useRef<HTMLElement | null>(null);
  const wrapperRef = useRef<HTMLDivElement | null>(null);

  const virtual = useVirtualGrid({
    scrollRef: mainRef,
    gridRef,
    wrapperRef,
    itemCount: visibleGames.length,
    estimatedRowHeight: 260,
    threshold: 60,
    overscanRows: 3,
  });

  // The rows drawn now, read by the effect below without making it run again: scrolling moves them
  const drawnRef = useRef(virtual);
  drawnRef.current = virtual;

  // When keyboard or gamepad jumps to an off-screen tile in a virtualized library,
  // scroll its row into view so the tile mounts immediately. Only a new selection, a new filter
  // or a new layout does: a wheel or the scrollbar leaving the selected tile behind keeps its place.
  // The game chosen, not its ring: the player on the page's controls ("At random") sees it too
  useEffect(() => {
    const drawn = drawnRef.current;
    if (!virtual.virtualized || chosenIdx < 0) return;
    if (chosenIdx >= drawn.startIndex && chosenIdx < drawn.endIndex) return;
    const scroller = mainRef.current;
    if (!scroller) return;
    const row = Math.floor(chosenIdx / virtual.columns);
    const targetTop = Math.max(0, row * virtual.rowHeight - Math.floor(scroller.clientHeight * 0.25));
    scroller.scrollTo({ top: targetTop, behavior: "auto" });
  }, [chosenIdx, listKey, virtual.virtualized, virtual.columns, virtual.rowHeight]);

  const slice = virtual.virtualized
    ? visibleGames.slice(virtual.startIndex, virtual.endIndex)
    : visibleGames;

  return (
    <main
      ref={mainRef}
      className="flex-1 overflow-y-auto mango-scroll px-8 py-6 relative z-10"
    >
      <div ref={wrapperRef}>
        {virtual.topSpacerPx > 0 && (
          <div style={{ height: virtual.topSpacerPx }} aria-hidden="true" />
        )}
        <div
          ref={gridRef}
          data-virtualized={virtual.virtualized ? "true" : undefined}
          className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-5 pb-10"
        >
          {slice.map((game, offset) => {
            const idx = virtual.startIndex + offset;
            return (
              <div
                key={game.id}
                ref={(el) => {
                  tileRefs.current[idx] = el;
                }}
                className="scroll-my-[72px]"
              >
                <GameTile
                  game={game}
                  lang={lang}
                  focused={idx === selectedIdx}
                  running={runningIds.has(game.id)}
                  updateInfo={updates[game.id]}
                  projectLabel={projectLabels.get(game.id)}
                  size="grid"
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
        </div>
        {virtual.bottomSpacerPx > 0 && (
          <div style={{ height: virtual.bottomSpacerPx }} aria-hidden="true" />
        )}
      </div>
    </main>
  );
};
