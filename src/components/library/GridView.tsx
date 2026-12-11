import React from "react";
import { GameTile } from "../GameTile";
import { type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import type { GameEntry, UpdateInfo } from "../../types/mango";

interface GridViewProps {
  gridRef: React.RefObject<HTMLDivElement | null>;
  visibleGames: GameEntry[];
  tileRefs: React.RefObject<(HTMLDivElement | null)[]>;
  lang: Lang;
  selectedIdx: number;
  runningIds: Set<string>;
  updates: Record<string, UpdateInfo>;
  projectLabels: Map<string, string>;
  setSelectedIdx: React.Dispatch<React.SetStateAction<number>>;
  handleLaunch: (game: GameEntry) => Promise<void>;
  setDetailGameId: React.Dispatch<React.SetStateAction<string | null>>;
}

export const GridView: React.FC<GridViewProps> = ({
  gridRef,
  visibleGames,
  tileRefs,
  lang,
  selectedIdx,
  runningIds,
  updates,
  projectLabels,
  setSelectedIdx,
  handleLaunch,
  setDetailGameId,
}) => (
  <main className="flex-1 overflow-y-auto mango-scroll px-8 py-6 relative z-10">
    <div
      ref={gridRef}
      className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-5 pb-10"
    >
      {visibleGames.map((game, idx) => (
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
          />
        </div>
      ))}
    </div>
  </main>
);
