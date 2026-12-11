import React, { useCallback, useEffect } from "react";
import type { MainTab } from "../components/TopBar";
import type { CatalogGroup } from "../lib/catalogGroups";
import { activateFocused, topDialog } from "../lib/dialog";
import { useGamepad, type PadAction } from "../lib/gamepad";
import { focusedTileKey, moveInGrid, moveInWindow } from "../lib/gridNav";
import { sounds } from "../lib/sounds";
import type { GameEntry, MangoConfig } from "../types/mango";

const TAB_ORDER: MainTab[] = ["library", "catalog"];

const ARROWS = new Map<string, PadAction>([
  ["ArrowLeft", "left"],
  ["ArrowRight", "right"],
  ["ArrowUp", "up"],
  ["ArrowDown", "down"],
]);

interface UseAppNavigationParams {
  /** The first launch's screens, over everything else. */
  setupOpen: boolean;
  onSetupBack: () => void;
  gridRef: React.RefObject<HTMLDivElement | null>;
  openGroup: CatalogGroup | null;
  setOpenGameKey: React.Dispatch<React.SetStateAction<string | null>>;
  prepareGame: GameEntry | null;
  setPrepareGameId: React.Dispatch<React.SetStateAction<string | null>>;
  artworkGame: GameEntry | null;
  setArtworkGameId: React.Dispatch<React.SetStateAction<string | null>>;
  detailGame: GameEntry | null;
  setDetailGameId: React.Dispatch<React.SetStateAction<string | null>>;
  updatesOpen: boolean;
  setUpdatesOpen: React.Dispatch<React.SetStateAction<boolean>>;
  settingsOpen: boolean;
  setSettingsOpen: React.Dispatch<React.SetStateAction<boolean>>;
  addOpen: boolean;
  setAddOpen: React.Dispatch<React.SetStateAction<boolean>>;
  anyModalOpen: boolean;
  setActiveTab: React.Dispatch<React.SetStateAction<MainTab>>;
  activeTab: MainTab;
  catalogContainerRef: React.RefObject<HTMLDivElement | null>;
  visibleGames: GameEntry[];
  setSelectedIdx: React.Dispatch<React.SetStateAction<number>>;
  config: MangoConfig;
  focusedGame: GameEntry;
  runningIds: Set<string>;
  handleLaunch: (game: GameEntry) => Promise<void>;
}

/**
 * Keyboard and gamepad navigation: one handler for both, which moves the focus in the library
 * and the catalog, switches tabs, opens and closes the windows. Returns the gamepad name.
 */
export function useAppNavigation({
  setupOpen,
  onSetupBack,
  gridRef,
  openGroup,
  setOpenGameKey,
  prepareGame,
  setPrepareGameId,
  artworkGame,
  setArtworkGameId,
  detailGame,
  setDetailGameId,
  updatesOpen,
  setUpdatesOpen,
  settingsOpen,
  setSettingsOpen,
  addOpen,
  setAddOpen,
  anyModalOpen,
  setActiveTab,
  activeTab,
  catalogContainerRef,
  visibleGames,
  setSelectedIdx,
  config,
  focusedGame,
  runningIds,
  handleLaunch,
}: UseAppNavigationParams) {
  const getGridColumns = useCallback(() => {
    const el = gridRef.current;
    if (!el) return 1;
    const cols = window
      .getComputedStyle(el)
      .gridTemplateColumns.split(" ")
      .filter(Boolean).length;
    return Math.max(1, cols);
  }, []);

  // Unified Nintendo Switch 2 navigation handler (Keyboard + Gamepad)
  const handleNavAction = useCallback(
    (action: PadAction) => {
      if (setupOpen) {
        const screen = topDialog();
        if (action === "back") {
          onSetupBack();
        } else if (!screen) {
          return;
        } else if (action === "confirm") {
          activateFocused(screen);
        } else if (action === "left" || action === "right" || action === "up" || action === "down") {
          if (moveInGrid(screen, action)) sounds.tick();
        }
        return;
      }

      if (action === "back") {
        // The prepare wizard first: it opens on its own after a catalog install, over a game
        // sheet the player may have opened meanwhile
        if (prepareGame) {
          sounds.back();
          setPrepareGameId(null);
        } else if (openGroup) {
          sounds.back();
          setOpenGameKey(null);
        } else if (artworkGame) {
          sounds.back();
          setArtworkGameId(null);
        } else if (detailGame) {
          sounds.back();
          setDetailGameId(null);
        } else if (updatesOpen) {
          sounds.back();
          setUpdatesOpen(false);
        } else if (settingsOpen) {
          sounds.back();
          setSettingsOpen(false);
        } else if (addOpen) {
          sounds.back();
          setAddOpen(false);
        }
        return;
      }

      if (anyModalOpen) {
        const dlg = topDialog();
        if (!dlg) return;
        if (action === "left" || action === "up") {
          if (moveInWindow(dlg, -1)) sounds.tick();
        } else if (action === "right" || action === "down") {
          if (moveInWindow(dlg, 1)) sounds.tick();
        } else if (action === "confirm") {
          activateFocused(dlg);
        }
        return;
      }

      if (action === "prevTab" || action === "nextTab") {
        sounds.tick();
        setActiveTab((prev) => {
          const idx = TAB_ORDER.indexOf(prev);
          const nextIdx =
            action === "nextTab"
              ? (idx + 1) % TAB_ORDER.length
              : (idx - 1 + TAB_ORDER.length) % TAB_ORDER.length;
          return TAB_ORDER[nextIdx];
        });
        return;
      }

      if (activeTab === "catalog") {
        const cat = catalogContainerRef.current;
        if (!cat) return;
        if (action === "left" || action === "right" || action === "up" || action === "down") {
          if (moveInGrid(cat, action)) sounds.tick();
        } else if (action === "confirm") {
          activateFocused(cat);
        } else if (action === "details") {
          const key = focusedTileKey(cat);
          if (key) {
            sounds.confirm();
            setOpenGameKey(key);
          }
        }
        return;
      }

      if (activeTab !== "library" || visibleGames.length === 0) return;

      if (action === "left") {
        setSelectedIdx((i) => {
          const next = Math.max(0, i - 1);
          if (next !== i) sounds.tick();
          return next;
        });
      } else if (action === "right") {
        setSelectedIdx((i) => {
          const next = Math.min(visibleGames.length - 1, i + 1);
          if (next !== i) sounds.tick();
          return next;
        });
      } else if (action === "up" && config.view_mode === "grid") {
        const cols = getGridColumns();
        setSelectedIdx((i) => {
          const next = i - cols >= 0 ? i - cols : i;
          if (next !== i) sounds.tick();
          return next;
        });
      } else if (action === "down" && config.view_mode === "grid") {
        const cols = getGridColumns();
        setSelectedIdx((i) => {
          const next = Math.min(visibleGames.length - 1, i + cols);
          if (next !== i) sounds.tick();
          return next;
        });
      } else if (action === "confirm" && focusedGame) {
        if (runningIds.has(focusedGame.id)) {
          setDetailGameId(focusedGame.id);
        } else {
          handleLaunch(focusedGame);
        }
      } else if (action === "details" && focusedGame) {
        sounds.confirm();
        setDetailGameId(focusedGame.id);
      } else if (action === "update") {
        sounds.confirm();
        setUpdatesOpen(true);
      }
    },
    [
      setupOpen,
      onSetupBack,
      openGroup,
      prepareGame,
      artworkGame,
      detailGame,
      updatesOpen,
      settingsOpen,
      addOpen,
      anyModalOpen,
      activeTab,
      visibleGames.length,
      config.view_mode,
      getGridColumns,
      focusedGame,
      runningIds,
      handleLaunch,
    ]
  );

  const { padName } = useGamepad({
    layout: config.controller_layout,
    onAction: handleNavAction,
    enabled: true,
  });

  // Keyboard shortcuts mirroring controller actions without hijacking native buttons or modal inputs
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.altKey || e.metaKey) return;

      // Nothing to type in there: the arrows move as the controller does
      const arrow = setupOpen ? ARROWS.get(e.key) : undefined;
      if (arrow) {
        e.preventDefault();
        handleNavAction(arrow);
        return;
      }

      if (anyModalOpen) {
        if (e.key === "Escape" && !e.repeat) {
          e.preventDefault();
          handleNavAction("back");
        }
        return;
      }

      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT")
      ) {
        if (e.key === "Escape") target.blur();
        return;
      }

      const onNativeInteractive = Boolean(
        target?.closest('button, a, [role="switch"]')
      );

      // The catalog moves the same way; its buttons answer Enter and Space on their own
      const inCatalog = activeTab === "catalog";
      const lines = inCatalog || config.view_mode === "grid";
      // The game chosen with the arrows is the one Enter starts, not the button clicked before,
      // which still has the focus
      const chooses = e.key === "ArrowLeft" || e.key === "ArrowRight" || (lines && ARROWS.has(e.key));
      if (chooses && !inCatalog && onNativeInteractive) target?.blur();
      if (activeTab === "library" || inCatalog) {
        if (e.key === "ArrowLeft") {
          e.preventDefault();
          handleNavAction("left");
        } else if (e.key === "ArrowRight") {
          e.preventDefault();
          handleNavAction("right");
        } else if (e.key === "ArrowUp" && lines) {
          e.preventDefault();
          handleNavAction("up");
        } else if (e.key === "ArrowDown" && lines) {
          e.preventDefault();
          handleNavAction("down");
        } else if (!inCatalog && e.key === "Enter" && !e.repeat && !onNativeInteractive) {
          e.preventDefault();
          handleNavAction("confirm");
        } else if (
          !e.repeat &&
          (e.key.toLowerCase() === "x" ||
            (!inCatalog && e.key === " " && !onNativeInteractive))
        ) {
          e.preventDefault();
          handleNavAction("details");
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleNavAction, setupOpen, anyModalOpen, activeTab, config.view_mode]);

  return { padName };
}
