import React, { useEffect, useRef, useState } from "react";
import { formatArgs, parseArgs } from "../lib/args";
import { isDeliberateConfirm } from "../lib/confirm";
import { sanitizeCollectionColor } from "../lib/collections";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type {
  CompletionStatus,
  EmulatorSettingsConfig,
  GameCollection,
  GameEntry,
  GlobalGraphicsConfig,
  LinuxGameOptions,
  UpdateInfo,
} from "../types/mango";
import { GameBackupsTab } from "./GameBackupsTab";
import { GameCemuPacksTab } from "./GameCemuPacksTab";
import { GameDiagnosticsTab } from "./GameDiagnosticsTab";
import { GameModsTab } from "./GameModsTab";
import { AdvancedTab } from "./drawer/AdvancedTab";
import { DrawerActions } from "./drawer/DrawerActions";
import { DrawerTabs, visibleDrawerTabs, type DrawerTab } from "./drawer/DrawerTabs";
import { DrawerTitle } from "./drawer/DrawerTitle";
import { EmulatorGameTab } from "./drawer/EmulatorGameTab";
import { IniTab } from "./drawer/IniTab";
import { OverviewTab } from "./drawer/OverviewTab";

interface GameDetailDrawerProps {
  game: GameEntry;
  lang: Lang;
  running: boolean;
  initialTab?: DrawerTab;
  updateInfo?: UpdateInfo;
  updating: boolean;
  onClose: () => void;
  onLaunch: () => void;
  onStop: () => void;
  onCheckUpdate: () => void;
  onRunUpdate: () => void;
  onOpenArtwork: () => void;
  onOpenPrepare: () => void;
  onReinstall: () => void;
  /** For an emulated game: its recomp in the catalog, when there is one. */
  recompName?: string;
  onOpenRecomp?: () => void;
  /** For an emulated game: what the player's controller does in it, a line each. */
  playHints: string[];
  /** Starts the game on its project's own screen, which Mango otherwise skips. */
  onOpenProjectScreen?: () => void;
  onCreateShortcut: () => void;
  onAddToSteam?: () => void;
  onToggleFavorite: () => void;
  onSetCompletionStatus?: (status: CompletionStatus | null) => void;
  collections?: GameCollection[];
  onToggleCollection?: (collectionId: string) => void;
  onManageCollections?: () => void;
  onRemove: () => Promise<void> | void;
  onSaveMeta: (updated: GameEntry) => Promise<void> | void;
  onToggleGlobalGraphics: (enabled: boolean) => void;
  onOpenGlobalGraphics: () => void;
  emulatorSettings: EmulatorSettingsConfig;
  globalGraphics?: GlobalGraphicsConfig;
  onSaveEmulatorOverrides: (overrides: Record<string, unknown> | null) => Promise<void>;
  onOpenEmulatorSettings: () => void;
  linuxOptions?: LinuxGameOptions;
  onChangeLinuxOptions?: (next: LinuxGameOptions) => void;
  onToast: (msg: string) => void;
}

export const GameDetailDrawer: React.FC<GameDetailDrawerProps> = ({
  game,
  lang,
  running,
  initialTab,
  updateInfo,
  updating,
  onClose,
  onLaunch,
  onStop,
  onCheckUpdate,
  onRunUpdate,
  onOpenArtwork,
  onOpenPrepare,
  onReinstall,
  recompName,
  onOpenRecomp,
  playHints,
  onOpenProjectScreen,
  onCreateShortcut,
  onAddToSteam,
  onToggleFavorite,
  onSetCompletionStatus,
  collections,
  onToggleCollection,
  onManageCollections,
  onRemove,
  onSaveMeta,
  onToggleGlobalGraphics,
  onOpenGlobalGraphics,
  emulatorSettings,
  globalGraphics,
  onSaveEmulatorOverrides,
  onOpenEmulatorSettings,
  linuxOptions,
  onChangeLinuxOptions,
  onToast,
}) => {
  const asideRef = useRef<HTMLElement | null>(null);
  const emulated = game.adapter === "emulated";
  const isCemuPacks = emulated && game.platform === "Wii U" && Boolean(game.rom?.game_code);
  const hasModsOrPacks = Boolean(game.mods_dir) || isCemuPacks;

  const availableTabs = visibleDrawerTabs(emulated, hasModsOrPacks, Boolean(game.logs_dir));
  const [tab, setTab] = useState<DrawerTab>(() =>
    initialTab && availableTabs.includes(initialTab) ? initialTab : "overview"
  );

  useEffect(() => {
    if (initialTab && availableTabs.includes(initialTab)) {
      setTab(initialTab);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialTab, game.id]);

  useDialog(asideRef, {
    onTab: (delta) => {
      if (availableTabs.length <= 1) return false;
      sounds.tick();
      setTab((prev) => {
        const idx = availableTabs.indexOf(prev);
        const next = ((idx < 0 ? 0 : idx) + delta + availableTabs.length) % availableTabs.length;
        return availableTabs[next];
      });
      return true;
    },
  });
  const [editName, setEditName] = useState(game.name);
  const [editArgs, setEditArgs] = useState(() => formatArgs(game.launch_args));
  const [editRepo, setEditRepo] = useState(game.repo || "");
  const [editExe, setEditExe] = useState(game.exe_path);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const removeTimerRef = useRef<number | null>(null);
  // When the removal was armed: a double-click is not a confirmation
  const removeArmedAtRef = useRef(0);

  // Every library refresh (covers found, a scan...) brings new arrays: the typed values are
  // reset when the arguments' text changes, not their array
  const argsText = formatArgs(game.launch_args);
  useEffect(() => {
    setEditName(game.name);
    setEditArgs(argsText);
    setEditRepo(game.repo || "");
    setEditExe(game.exe_path);
    setConfirmRemove(false);
  }, [game.id, game.name, argsText, game.repo, game.exe_path]);

  useEffect(() => {
    return () => {
      if (removeTimerRef.current !== null) {
        window.clearTimeout(removeTimerRef.current);
      }
    };
  }, []);

  const handleSaveAdvanced = () => {
    const args = parseArgs(editArgs);
    sounds.confirm();
    onSaveMeta({
      ...game,
      name: editName.trim() || game.name,
      exe_path: editExe.trim() || game.exe_path,
      launch_args: args,
      repo: editRepo.trim() || null,
      manual: true,
    });
  };

  const handleRemoveClick = () => {
    if (!confirmRemove) {
      sounds.tick();
      removeArmedAtRef.current = Date.now();
      setConfirmRemove(true);
      if (removeTimerRef.current !== null) {
        window.clearTimeout(removeTimerRef.current);
      }
      removeTimerRef.current = window.setTimeout(() => {
        setConfirmRemove(false);
        removeTimerRef.current = null;
      }, 3500);
      return;
    }
    if (!isDeliberateConfirm(removeArmedAtRef.current)) return;
    setConfirmRemove(false);
    if (removeTimerRef.current !== null) {
      window.clearTimeout(removeTimerRef.current);
      removeTimerRef.current = null;
    }
    onRemove();
  };

  return (
    <div
      className="fixed inset-0 z-40 flex justify-end bg-black/50 backdrop-blur-[2px]"
      {...closeOnBackdrop(onClose)}
    >
      <aside
        ref={asideRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="drawer-game-title"
        tabIndex={-1}
        className="w-full max-w-[460px] h-full flex flex-col shadow-2xl animate-fade-up"
        style={{
          background: "var(--bg-surface)",
          borderLeft: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header with subtle game accent gradient */}
        <div
          className="px-6 pt-5 pb-4 relative overflow-hidden shrink-0"
          style={{
            background: `linear-gradient(135deg, ${sanitizeCollectionColor(game.accent_color)}28 0%, transparent 75%)`,
            borderBottom: "1px solid var(--border-subtle)",
          }}
        >
          <DrawerTitle
            game={game}
            lang={lang}
            onToggleFavorite={onToggleFavorite}
            onClose={onClose}
          />

          {/* Primary Play / Prepare / Update buttons */}
          <DrawerActions
            game={game}
            lang={lang}
            running={running}
            updateInfo={updateInfo}
            updating={updating}
            onLaunch={onLaunch}
            onStop={onStop}
            onCheckUpdate={onCheckUpdate}
            onRunUpdate={onRunUpdate}
            onOpenPrepare={onOpenPrepare}
            onReinstall={onReinstall}
            onOpenProjectScreen={onOpenProjectScreen}
          />

          {/* Drawer Tabs */}
          <DrawerTabs
            lang={lang}
            emulated={emulated}
            hasMods={hasModsOrPacks}
            hasLogs={Boolean(game.logs_dir)}
            isCemuPacks={isCemuPacks}
            tab={tab}
            setTab={setTab}
          />
        </div>

        {/* Drawer Body: a tab opens at its top, wherever the one before was scrolled to */}
        <div key={tab} className="p-6 overflow-y-auto mango-scroll flex-1 space-y-5">
          {tab === "overview" && (
            <OverviewTab
              game={game}
              lang={lang}
              running={running}
              updateInfo={updateInfo}
              updating={updating}
              recompName={recompName}
              onOpenRecomp={onOpenRecomp}
              playHints={playHints}
              onReinstall={onReinstall}
              onOpenPrepare={onOpenPrepare}
              onRunUpdate={onRunUpdate}
              onOpenArtwork={onOpenArtwork}
              onCreateShortcut={onCreateShortcut}
              onAddToSteam={onAddToSteam}
              collections={collections}
              onToggleCollection={onToggleCollection}
              onManageCollections={onManageCollections}
              onSetCompletionStatus={onSetCompletionStatus}
              onToast={onToast}
              setTab={setTab}
            />
          )}

          {tab === "ini" &&
            (emulated ? (
              <EmulatorGameTab
                game={game}
                lang={lang}
                emulatorSettings={emulatorSettings}
                globalGraphics={globalGraphics}
                onToggleGlobalGraphics={onToggleGlobalGraphics}
                onSaveOverrides={onSaveEmulatorOverrides}
                onOpenEmulatorSettings={onOpenEmulatorSettings}
                onOpenGlobalGraphics={onOpenGlobalGraphics}
                onClose={onClose}
              />
            ) : (
              <IniTab
                game={game}
                lang={lang}
                onClose={onClose}
                onToggleGlobalGraphics={onToggleGlobalGraphics}
                onOpenGlobalGraphics={onOpenGlobalGraphics}
              />
            ))}

          {tab === "mods" &&
            (isCemuPacks ? (
              <GameCemuPacksTab
                game={game}
                lang={lang}
                running={running}
                onToast={onToast}
              />
            ) : (
              <GameModsTab game={game} lang={lang} onToast={onToast} />
            ))}

          {tab === "saves" && (
            <GameBackupsTab
              game={game}
              lang={lang}
              running={running}
              onToast={onToast}
            />
          )}

          {tab === "diag" && (
            <GameDiagnosticsTab game={game} lang={lang} onToast={onToast} />
          )}

          {tab === "paths" && (
            <AdvancedTab
              game={game}
              lang={lang}
              editName={editName}
              setEditName={setEditName}
              editExe={editExe}
              setEditExe={setEditExe}
              editArgs={editArgs}
              setEditArgs={setEditArgs}
              editRepo={editRepo}
              setEditRepo={setEditRepo}
              confirmRemove={confirmRemove}
              linuxOptions={linuxOptions}
              onChangeLinuxOptions={onChangeLinuxOptions}
              onSaveAdvanced={handleSaveAdvanced}
              onOpenPrepare={onOpenPrepare}
              onRemoveClick={handleRemoveClick}
              onToast={onToast}
            />
          )}
        </div>
      </aside>
    </div>
  );
};
