import React, { useCallback, useEffect, useState } from "react";
import type { MainTab } from "../components/TopBar";
import type { CatalogGroup } from "../lib/catalogGroups";
import { activateFocused, topDialog, topDialogHandlers } from "../lib/dialog";
import { useGamepad, type PadAction } from "../lib/gamepad";
import {
  enterGrid,
  focusedTileKey,
  leaveControls,
  moveAround,
  moveInGrid,
  moveInWindow,
  usingMouse,
  type NavDirection,
} from "../lib/gridNav";
import { sounds } from "../lib/sounds";
import type { GameEntry, MangoConfig } from "../types/mango";

const TAB_ORDER: MainTab[] = ["library", "catalog"];

const ARROWS = new Map<string, NavDirection>([
  ["ArrowLeft", "left"],
  ["ArrowRight", "right"],
  ["ArrowUp", "up"],
  ["ArrowDown", "down"],
]);

const isDirection = (action: PadAction): action is NavDirection =>
  action === "left" || action === "right" || action === "up" || action === "down";

/** The controls around the games: the top bar, the filters, the buttons of the game chosen. */
const controls = () => Array.from(document.querySelectorAll<HTMLElement>("[data-nav-menu]"));

/** The control the player moved to with the controller or the arrows, if they are on one. */
function onControl(): HTMLElement | null {
  const active = document.activeElement;
  if (usingMouse() || !(active instanceof HTMLElement)) return null;
  return controls().find((root) => root.contains(active)) ? active : null;
}

interface UseAppNavigationParams {
  /** The first launch's screens, over everything else. */
  setupOpen: boolean;
  onSetupBack: () => void;
  /** The runtime an emulator needs, offered over whatever asked for it. */
  runtimeOpen: boolean;
  closeRuntime: () => void;
  /** Pre-launch save sync prompt (higher priority than drawers/modals). */
  syncPromptOpen: boolean;
  onCloseSyncPrompt: () => void;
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
  closeSettings: () => void;
  addOpen: boolean;
  setAddOpen: React.Dispatch<React.SetStateAction<boolean>>;
  albumOpen: boolean;
  setAlbumOpen: React.Dispatch<React.SetStateAction<boolean>>;
  activityOpen: boolean;
  setActivityOpen: React.Dispatch<React.SetStateAction<boolean>>;
  collectionsOpen: boolean;
  setCollectionsOpen: React.Dispatch<React.SetStateAction<boolean>>;
  anyModalOpen: boolean;
  setActiveTab: React.Dispatch<React.SetStateAction<MainTab>>;
  activeTab: MainTab;
  catalogContainerRef: React.RefObject<HTMLDivElement | null>;
  visibleGames: GameEntry[];
  selectedIdx: number;
  /** The library's tile the player chose, which stands for all the games among the controls. */
  selectedTile: () => HTMLElement | null;
  setSelectedIdx: React.Dispatch<React.SetStateAction<number>>;
  config: MangoConfig;
  focusedGame: GameEntry;
  runningIds: Set<string>;
  handleLaunch: (game: GameEntry) => Promise<void>;
  onToggleFavorite?: (game: GameEntry) => void;
  onOpenSettingsForGame?: (game: GameEntry) => void;
}

/**
 * Keyboard and gamepad navigation: one handler for both, which moves the focus in the library
 * and the catalog, switches tabs, opens and closes the windows. Returns the gamepad name.
 */
export function useAppNavigation({
  setupOpen,
  onSetupBack,
  runtimeOpen,
  closeRuntime,
  syncPromptOpen,
  onCloseSyncPrompt,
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
  closeSettings,
  addOpen,
  setAddOpen,
  albumOpen,
  setAlbumOpen,
  activityOpen,
  setActivityOpen,
  collectionsOpen,
  setCollectionsOpen,
  anyModalOpen,
  setActiveTab,
  activeTab,
  catalogContainerRef,
  visibleGames,
  selectedIdx,
  selectedTile,
  setSelectedIdx,
  config,
  focusedGame,
  runningIds,
  handleLaunch,
  onToggleFavorite,
  onOpenSettingsForGame,
}: UseAppNavigationParams) {
  const getGridColumns = useCallback(() => {
    const el = gridRef.current;
    if (!el) return 1;
    const cols = window
      .getComputedStyle(el)
      .gridTemplateColumns.split(" ")
      .filter(Boolean).length;
    return Math.max(1, cols);
  }, [gridRef]);

  /** The game a direction leads to in the library, or -1 past the last one on that side. */
  const nextGame = useCallback(
    (i: number, direction: NavDirection): number => {
      const count = visibleGames.length;
      if (direction === "left") return i > 0 ? i - 1 : -1;
      if (direction === "right") return i < count - 1 ? i + 1 : -1;
      // The carousel is one line
      if (config.view_mode !== "grid") return -1;
      const cols = getGridColumns();
      if (direction === "up") return i >= cols ? i - cols : -1;
      // Down to the next line, to its last game when it is shorter
      return Math.floor(i / cols) < Math.floor((count - 1) / cols)
        ? Math.min(count - 1, i + cols)
        : -1;
    },
    [visibleGames.length, config.view_mode, getGridColumns]
  );

  /** Back from the controls to the games: the library's chosen one, or the catalog's closest. */
  const leaveToTheList = useCallback(
    (from: HTMLElement, direction: NavDirection) => {
      const cat = catalogContainerRef.current;
      leaveControls();
      if (activeTab === "catalog" && cat) enterGrid([cat], from, direction);
    },
    [activeTab, catalogContainerRef]
  );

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
        // Give the topmost modal (e.g. Album lightbox) first chance to handle Back internally
        if (topDialogHandlers()?.onBack?.()) {
          return;
        }
        // The prepare wizard first: it opens on its own after a catalog install, over a game
        // sheet the player may have opened meanwhile
        if (syncPromptOpen) {
          onCloseSyncPrompt();
        } else if (runtimeOpen) {
          closeRuntime();
        } else if (prepareGame) {
          sounds.back();
          setPrepareGameId(null);
        } else if (openGroup) {
          sounds.back();
          setOpenGameKey(null);
        } else if (collectionsOpen) {
          sounds.back();
          setCollectionsOpen(false);
        } else if (artworkGame) {
          sounds.back();
          setArtworkGameId(null);
        } else if (settingsOpen) {
          closeSettings();
        } else if (detailGame) {
          sounds.back();
          setDetailGameId(null);
        } else if (activityOpen) {
          sounds.back();
          setActivityOpen(false);
        } else if (albumOpen) {
          sounds.back();
          setAlbumOpen(false);
        } else if (updatesOpen) {
          sounds.back();
          setUpdatesOpen(false);
        } else if (addOpen) {
          sounds.back();
          setAddOpen(false);
        } else {
          const control = onControl();
          if (control) {
            sounds.back();
            leaveToTheList(control, "down");
          }
        }
        return;
      }

      if (anyModalOpen) {
        const dlg = topDialog();
        if (!dlg) return;
        const handlers = topDialogHandlers();
        if (isDirection(action)) {
          if (handlers?.onDirection?.(action)) return;
          const delta = action === "left" || action === "up" ? -1 : 1;
          if (moveInWindow(dlg, delta)) sounds.tick();
        } else if (action === "prevTab" || action === "nextTab") {
          if (handlers?.onTab?.(action === "nextTab" ? 1 : -1)) {
            dlg.focus({ preventScroll: true });
          }
        } else if (action === "confirm") {
          activateFocused(dlg);
        }
        return;
      }

      // On the controls around the games: they move there, A presses them
      const control = onControl();
      if (control) {
        if (isDirection(action)) {
          const list = activeTab === "catalog" ? catalogContainerRef.current : selectedTile();
          const moved = moveAround(controls(), action, list, false);
          if (moved === "list") leaveToTheList(control, action);
          if (moved) sounds.tick();
        } else if (action === "confirm") {
          const root = controls().find((r) => r.contains(control));
          if (root) activateFocused(root);
        } else if (action === "update" && activeTab === "library") {
          // As the hint bar says: the favorite of the game chosen, which the controls stand for
          if (focusedGame && onToggleFavorite) {
            onToggleFavorite(focusedGame);
          } else {
            sounds.confirm();
            setUpdatesOpen(true);
          }
        }
        if (action !== "prevTab" && action !== "nextTab") return;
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
        if (isDirection(action)) {
          // Above its first line, the top bar
          const from = document.activeElement;
          const moved =
            moveInGrid(cat, action) ||
            (action === "up" && from instanceof HTMLElement && cat.contains(from)
              ? enterGrid(controls(), from, "up")
              : false);
          if (moved) sounds.tick();
        } else if (action === "confirm") {
          // On a tile, its sheet: A used to install the game at once, and a controller going from
          // tile to tile installed nine in a minute. The sheet tells what an install will put where
          const key = focusedTileKey(cat);
          if (key) {
            sounds.confirm();
            setOpenGameKey(key);
          } else {
            activateFocused(cat);
          }
        } else if (action === "details") {
          const key = focusedTileKey(cat);
          if (key) {
            sounds.confirm();
            setOpenGameKey(key);
          }
        }
        return;
      }

      if (activeTab !== "library") return;
      if (visibleGames.length === 0) {
        // Nothing to choose here: the controls, from the middle of the screen
        if (isDirection(action) && moveAround(controls(), action, null, false)) sounds.tick();
        return;
      }

      if (isDirection(action)) {
        // Past the games on that side, the controls there
        const next = nextGame(selectedIdx, action);
        if (next >= 0) {
          sounds.tick();
          setSelectedIdx(next);
        } else if (moveAround(controls(), action, selectedTile(), true)) {
          sounds.tick();
        }
      } else if (action === "confirm" && focusedGame) {
        if (runningIds.has(focusedGame.id)) {
          setDetailGameId(focusedGame.id);
        } else {
          handleLaunch(focusedGame);
        }
      } else if (action === "details" && focusedGame) {
        sounds.confirm();
        setDetailGameId(focusedGame.id);
      } else if (action === "update" && focusedGame && onToggleFavorite) {
        onToggleFavorite(focusedGame);
      } else if (action === "update") {
        sounds.confirm();
        setUpdatesOpen(true);
      }
    },
    [
      setupOpen,
      onSetupBack,
      syncPromptOpen,
      onCloseSyncPrompt,
      runtimeOpen,
      closeRuntime,
      openGroup,
      prepareGame,
      collectionsOpen,
      artworkGame,
      detailGame,
      activityOpen,
      albumOpen,
      updatesOpen,
      settingsOpen,
      closeSettings,
      addOpen,
      anyModalOpen,
      activeTab,
      visibleGames.length,
      selectedIdx,
      selectedTile,
      nextGame,
      leaveToTheList,
      focusedGame,
      runningIds,
      handleLaunch,
      onToggleFavorite,
      catalogContainerRef,
      setActiveTab,
      setAddOpen,
      setAlbumOpen,
      setActivityOpen,
      setCollectionsOpen,
      setArtworkGameId,
      setDetailGameId,
      setOpenGameKey,
      setPrepareGameId,
      setSelectedIdx,
      setUpdatesOpen,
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
      // Ctrl+E opens Game Settings directly for the focused game in the library
      if (
        (e.ctrlKey || e.metaKey) &&
        !e.altKey &&
        !e.shiftKey &&
        !e.repeat &&
        e.key.toLowerCase() === "e" &&
        !anyModalOpen &&
        !onControl() &&
        activeTab === "library" &&
        focusedGame &&
        onOpenSettingsForGame
      ) {
        const target = e.target as HTMLElement | null;
        if (
          target &&
          (target.tagName === "INPUT" ||
            target.tagName === "TEXTAREA" ||
            target.tagName === "SELECT")
        ) {
          return;
        }
        e.preventDefault();
        sounds.confirm();
        onOpenSettingsForGame(focusedGame);
        return;
      }

      if (e.ctrlKey || e.altKey || e.metaKey) return;

      const arrow = ARROWS.get(e.key);
      // Nothing to type in there: the arrows move as the controller does
      if (setupOpen && arrow) {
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

      // On a catalog tile reached with the arrows, Enter opens its sheet as A does: never an
      // install at once
      if (
        activeTab === "catalog" &&
        e.key === "Enter" &&
        !e.repeat &&
        !usingMouse() &&
        target?.closest("[data-nav-tile]")
      ) {
        e.preventDefault();
        handleNavAction("confirm");
        return;
      }

      // On the controls around the games, reached with the arrows: Enter and Space press them
      if (onControl()) {
        if (arrow || (e.key === "Escape" && !e.repeat)) {
          e.preventDefault();
          handleNavAction(arrow ?? "back");
        } else if (
          activeTab === "library" &&
          !e.repeat &&
          e.key.toLowerCase() === "f" &&
          focusedGame &&
          onToggleFavorite
        ) {
          // F, as Y: the favorite of the game chosen
          e.preventDefault();
          onToggleFavorite(focusedGame);
        }
        return;
      }

      const onNativeInteractive = Boolean(
        target?.closest('button, a, [role="switch"]')
      );

      // The catalog moves the same way; its buttons answer Enter and Space on their own
      const inCatalog = activeTab === "catalog";
      // The game chosen with the arrows is the one Enter starts, not the button clicked before,
      // which still has the focus
      if (arrow && !inCatalog && onNativeInteractive) target?.blur();
      if (activeTab === "library" || inCatalog) {
        if (arrow) {
          e.preventDefault();
          handleNavAction(arrow);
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
        } else if (
          !inCatalog &&
          !e.repeat &&
          !onNativeInteractive &&
          e.key.toLowerCase() === "f" &&
          focusedGame &&
          onToggleFavorite
        ) {
          e.preventDefault();
          onToggleFavorite(focusedGame);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    handleNavAction,
    setupOpen,
    anyModalOpen,
    activeTab,
    focusedGame,
    onToggleFavorite,
    onOpenSettingsForGame,
  ]);

  // On the controls of the page, the game chosen shows no ring: only one thing is chosen at a time
  const [onPageControls, setOnPageControls] = useState(false);
  useEffect(() => {
    const check = () =>
      setOnPageControls(Boolean(onControl()?.closest('[data-nav-menu="page"]')));
    // Once the focus has left, the next element has it
    const later = () => requestAnimationFrame(check);
    document.addEventListener("focusin", check);
    document.addEventListener("focusout", later);
    window.addEventListener("pointerdown", later, true);
    return () => {
      document.removeEventListener("focusin", check);
      document.removeEventListener("focusout", later);
      window.removeEventListener("pointerdown", later, true);
    };
  }, []);

  return { padName, onPageControls };
}
