import { useCallback, useEffect, useRef, useState } from "react";
import type { MainTab } from "../components/TopBar";
import { follow } from "../lib/follow";
import type { GameEntry } from "../types/mango";

interface UseLibrarySelectionParams {
  visibleGames: GameEntry[];
  activeTab: MainTab;
  viewMode: string;
}

/**
 * Tracks the focused library tile, preserves selection by game ID across background scans or
 * re-sorts, clamps out-of-range indices, and keeps the focused tile smoothly scrolled into view.
 */
export function useLibrarySelection({
  visibleGames,
  activeTab,
  viewMode,
}: UseLibrarySelectionParams) {
  const [selectedIdx, setSelectedIdx] = useState(0);
  const tileRefs = useRef<(HTMLDivElement | null)[]>([]);
  const focusedIdRef = useRef<string | null>(null);
  const keepFocusRef = useRef<string | null>(null);

  const rememberFocus = useCallback(() => {
    keepFocusRef.current = focusedIdRef.current;
  }, []);

  useEffect(() => {
    const kept = visibleGames.findIndex((g) => g.id === keepFocusRef.current);
    keepFocusRef.current = null;
    if (kept >= 0) setSelectedIdx(kept);
  }, [visibleGames]);

  useEffect(() => {
    tileRefs.current.length = visibleGames.length;
    if (selectedIdx >= visibleGames.length && visibleGames.length > 0) {
      setSelectedIdx(visibleGames.length - 1);
    }
  }, [visibleGames.length, selectedIdx]);

  const focusedGame = visibleGames[selectedIdx] ?? null;
  focusedIdRef.current = focusedGame?.id ?? null;

  // The page follows the focused tile, kept in the middle of the carousel
  useEffect(() => {
    if (activeTab !== "library") return;
    const node = tileRefs.current[selectedIdx];
    if (node) follow(node, viewMode === "carousel");
  }, [selectedIdx, activeTab, viewMode]);

  return {
    selectedIdx,
    setSelectedIdx,
    tileRefs,
    focusedGame,
    rememberFocus,
  };
}
