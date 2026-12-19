import React, { useCallback, useEffect, useImperativeHandle, useRef, useState } from "react";
import { api, samePath } from "../lib/api";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { formatBackendError, resolveLang, t, type TranslationKey } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import { LINUX } from "../lib/system";
import type {
  DiscoveredFolder,
  Dlss5Status,
  EmulatorSettingsConfig,
  GameEntry,
  GlobalGraphicsConfig,
  MangoConfig,
  ProfileImportResult,
  SystemDiagnostics,
} from "../types/mango";
import type { PersistConfig } from "../hooks/useSettingsActions";
import { mergeEmulatorSettings } from "../lib/emulators";
import { countActiveGraphicsOverrides } from "../lib/graphics";
import { EMULATED_PLATFORMS, type Platform } from "../lib/platforms";
import { EmulatorsView } from "./EmulatorsView";
import { GraphicsView } from "./GraphicsView";
import type { Dlss5BusyAction } from "./graphics/Dlss5VaultCard";
import { ArtworkSection } from "./settings/ArtworkSection";
import { CatalogUrlSection } from "./settings/CatalogUrlSection";
import { ConsolesSection } from "./settings/ConsolesSection";
import { DefaultInstallSection } from "./settings/DefaultInstallSection";
import { DumpDirsSection } from "./settings/DumpDirsSection";
import { PreferencesSection } from "./settings/PreferencesSection";
import { ScanDirsSection } from "./settings/ScanDirsSection";
import { SettingsHeader } from "./settings/SettingsHeader";
import { SystemStrip } from "./settings/SystemStrip";

export type SettingsTab = "general" | "graphics" | "emulators";
const SETTINGS_TABS: SettingsTab[] = ["general", "graphics", "emulators"];

/** What the keyboard and the controller ask of the window. */
export interface SettingsWindow {
  /** Closes it as its cross does, with what was changed kept. */
  close: () => void;
}

type FolderSetting = "dump_dirs" | "scan_dirs";

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

interface SettingsModalProps {
  ref?: React.Ref<SettingsWindow>;
  config: MangoConfig;
  initialTab?: SettingsTab;
  initialEmulatorPlatform?: Platform;
  library: GameEntry[];
  libraryVersion: number;
  fetchingArtwork: boolean;
  onClose: () => void;
  onSave: PersistConfig;
  /** What is still to change once this window is gone, in the settings as they are then. */
  onLater: (how: (now: MangoConfig) => MangoConfig) => void;
  onFetchArtworkNow: (
    cfg: MangoConfig,
    force: boolean,
    provider: "auto" | "nintendo" | "steamgriddb"
  ) => void;
  onChangeGlobalGraphics: (next: GlobalGraphicsConfig) => void;
  onApplyGlobalGraphicsAll: (cfg: GlobalGraphicsConfig) => Promise<void>;
  /** False when they could not be saved: the player was told why. */
  onSaveEmulatorSettings: (
    next: EmulatorSettingsConfig,
    console?: Platform
  ) => Promise<boolean>;
  onToggleGameGlobalGraphics: (gameId: string, enabled: boolean) => Promise<void>;
  onRestoreRemoved: () => void;
  onProfileImported?: (result: ProfileImportResult) => void;
  onToast: (msg: string) => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  ref,
  config,
  initialTab = "general",
  initialEmulatorPlatform,
  library,
  libraryVersion,
  fetchingArtwork,
  onClose,
  onSave,
  onLater,
  onFetchArtworkNow,
  onChangeGlobalGraphics,
  onApplyGlobalGraphicsAll,
  onSaveEmulatorSettings,
  onToggleGameGlobalGraphics,
  onRestoreRemoved,
  onProfileImported,
  onToast,
}) => {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const [activeTab, setActiveTab] = useState<SettingsTab>(initialTab);
  useDialog(dialogRef, {
    onTab: (delta) => {
      sounds.tick();
      setActiveTab((prev) => {
        const idx = SETTINGS_TABS.indexOf(prev);
        return SETTINGS_TABS[(idx + delta + SETTINGS_TABS.length) % SETTINGS_TABS.length];
      });
      return true;
    },
  });
  const [draft, setDraft] = useState<MangoConfig>({
    ...config,
    scan_dirs: [...config.scan_dirs],
    dump_dirs: [...(config.dump_dirs ?? [])],
    language: resolveLang(config.language),
    catalog_url: config.catalog_url || "",
  });
  const [opened, setOpened] = useState(draft);
  const savingRef = useRef(false);

  const [discovering, setDiscovering] = useState(false);
  const [discovered, setDiscovered] = useState<DiscoveredFolder[] | null>(null);
  const [sysDiag, setSysDiag] = useState<SystemDiagnostics | null>(null);
  const [selectedEmuPlatform, setSelectedEmuPlatform] = useState<Platform>(() =>
    initialEmulatorPlatform && EMULATED_PLATFORMS.includes(initialEmulatorPlatform)
      ? initialEmulatorPlatform
      : EMULATED_PLATFORMS[0] ?? "N64"
  );
  const [dlss5Status, setDlss5Status] = useState<Dlss5Status | null>(null);
  const [dlss5BusyAction, setDlss5BusyAction] = useState<Dlss5BusyAction>(null);
  const [dlss5Notes, setDlss5Notes] = useState<string[]>([]);
  const dlss5SeqRef = useRef(0);
  const dlss5BusyRef = useRef(false);
  const mountedRef = useRef(true);

  const lang = resolveLang(draft.language);
  const activeGfxCount = countActiveGraphicsOverrides(config.global_graphics);

  useEffect(() => {
    mountedRef.current = true;
    const seq = dlss5SeqRef;
    return () => {
      mountedRef.current = false;
      seq.current += 1;
    };
  }, []);

  useEffect(() => {
    setActiveTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    if (initialEmulatorPlatform && EMULATED_PLATFORMS.includes(initialEmulatorPlatform)) {
      setSelectedEmuPlatform(initialEmulatorPlatform);
    }
  }, [initialEmulatorPlatform]);

  const refreshDlss5 = useCallback(() => {
    if (LINUX) return;
    const seq = ++dlss5SeqRef.current;
    api
      .inspectDlss5()
      .then((st) => {
        if (mountedRef.current && seq === dlss5SeqRef.current) setDlss5Status(st);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (LINUX) return;
    refreshDlss5();
    const onFocus = () => refreshDlss5();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [libraryVersion, refreshDlss5]);

  const runDlss5Mutation = useCallback(
    async (action: Exclude<Dlss5BusyAction, null>, work: () => Promise<void>) => {
      if (dlss5BusyRef.current) return;
      dlss5BusyRef.current = true;
      setDlss5BusyAction(action);
      // Invalidate any in-flight inspectDlss5() so a stale PowerShell call never overwrites our result
      dlss5SeqRef.current += 1;
      try {
        await work();
      } catch (e) {
        if (mountedRef.current) {
          onToast(formatBackendError(lang, e));
          // Half of it may be done: the card says what there is
          refreshDlss5();
        }
      } finally {
        dlss5BusyRef.current = false;
        if (mountedRef.current) setDlss5BusyAction(null);
      }
    },
    [lang, onToast, refreshDlss5]
  );

  /** Imports all of it into the DLSS 5 vault, says how many files came, and leaves under the card what did not. */
  const importDlss5 = useCallback(
    async (paths: string[]) => {
      setDlss5Notes([]);
      const res = await api.importDlss5(paths);
      if (!mountedRef.current) return;
      dlss5SeqRef.current += 1;
      setDlss5Status(res.status);
      setDlss5Notes((res.notes ?? []).map((note) => formatBackendError(lang, note)));
      sounds.confirm();
      onToast(t(lang, "dlss5.importedToast", { count: res.imported_files.length }));
    },
    [lang, onToast]
  );

  const handleImportDlss5File = useCallback(() => {
    void runDlss5Mutation("file", async () => {
      const picked = await api.pickFile(t(lang, "dlss5.pickFile"), [
        "zip",
        "7z",
        "rar",
        "exe",
        "dll",
        "addon64",
        "addon",
        "cfg",
        "fx",
        "fxh",
        "addonfx",
      ]);
      if (picked) await importDlss5([picked]);
    });
  }, [importDlss5, lang, runDlss5Mutation]);

  const handleImportDlss5Folder = useCallback(() => {
    void runDlss5Mutation("folder", async () => {
      const picked = await api.pickFolder(t(lang, "dlss5.pickFolder"));
      if (picked) await importDlss5([picked]);
    });
  }, [importDlss5, lang, runDlss5Mutation]);

  const handleImportDlss5Paths = useCallback(
    (paths: string[]) => {
      void runDlss5Mutation("file", () => importDlss5(paths));
    },
    [importDlss5, runDlss5Mutation]
  );

  const handleDlss5Status = useCallback((next: Dlss5Status) => {
    dlss5SeqRef.current += 1;
    setDlss5Status(next);
  }, []);

  const handleClearDlss5 = useCallback(() => {
    void runDlss5Mutation("clear", async () => {
      const next = await api.clearDlss5Vault();
      if (!mountedRef.current) return;
      dlss5SeqRef.current += 1;
      setDlss5Status(next);
      setDlss5Notes([]);
      sounds.back();
      onToast(t(lang, "dlss5.cleared"));
    });
  }, [lang, onToast, runDlss5Mutation]);

  useEffect(() => {
    let cancelled = false;
    api
      .getSystemDiagnostics()
      .then((s) => {
        if (!cancelled) setSysDiag(s);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  // A folder may come once this window is gone, Windows having taken its time: it goes straight to
  // the settings then, unless "Cancel" gave it up
  const goneRef = useRef<"closed" | "given up" | null>(null);
  useEffect(() => {
    goneRef.current = null;
    return () => {
      goneRef.current ??= "closed";
    };
  }, []);
  const change = (how: (now: MangoConfig) => MangoConfig, said: string) => {
    if (goneRef.current === "given up") return;
    sounds.tick();
    // While this window is being kept, what comes is added after
    if (goneRef.current === null && !savingRef.current) {
      setDraft(how);
      return;
    }
    onLater(how);
    onToast(said);
  };

  const addFolder = (list: FolderSetting, dir: string) => {
    if (draft[list].some((d) => samePath(d, dir))) {
      onToast(t(lang, "set.alreadyAdded"));
      return;
    }
    change(
      (now) => ({ ...now, [list]: [...now[list], dir] }),
      t(lang, "set.folderAdded", { dir })
    );
  };

  const handlePickFolder = async (list: FolderSetting, title: TranslationKey) => {
    const dir = await api.pickFolder(t(lang, title));
    if (dir) addFolder(list, dir);
  };

  const handleRemoveFolder = (list: FolderSetting, dir: string) => {
    sounds.back();
    setDraft((prev) => ({ ...prev, [list]: prev[list].filter((d) => d !== dir) }));
  };

  const handleDiscoverDrives = async () => {
    sounds.tick();
    setDiscovering(true);
    try {
      const found = await api.discoverRecompFolders();
      setDiscovered(found);
    } catch {
      setDiscovered([]);
    } finally {
      setDiscovering(false);
    }
  };

  const handlePickDefaultInstall = async () => {
    const dir = await api.pickFolder(t(lang, "set.pickDefaultInstall"));
    if (dir) {
      change(
        (now) => ({ ...now, default_install_dir: dir }),
        t(lang, "toast.defaultInstallDir", { dir })
      );
    }
  };

  /**
   * Flushes any unsaved General draft fields to disk without closing the modal.
   * Returns false if a save is already running or was rejected by backend validation.
   */
  const flushDraft = async (): Promise<boolean> => {
    if (savingRef.current) return false;
    // Only what was changed here: the rest may have changed behind (the graphics tab, a dump
    // folder added in the prepare wizard). The covers' key always: a search from here saves it
    // too, and one taken out since would stay
    const changed = (Object.keys(draft) as (keyof MangoConfig)[]).filter(
      (key) => key === "steamgriddb_api_key" || !same(draft[key], opened[key])
    );
    const next: MangoConfig = {
      ...config,
      ...Object.fromEntries(changed.map((key) => [key, draft[key]])),
    };
    if (same(next, config)) {
      return true;
    }
    const key = next.steamgriddb_api_key.trim();
    const keyChanged = key !== config.steamgriddb_api_key.trim() && key.length > 0;
    savingRef.current = true;
    const kept = await onSave(next, !same(next.scan_dirs, config.scan_dirs), keyChanged);
    savingRef.current = false;
    if (kept) setOpened(draft);
    else setActiveTab("general");
    return kept;
  };

  /**
   * Closes the window, what was changed kept, however it is closed: a folder just added used to go
   * with the cross or with B, without a word. Only "Cancel" gives it up. False when it stays.
   */
  const handleClose = async (): Promise<boolean> => {
    const kept = await flushDraft();
    if (kept) onClose();
    return kept;
  };
  useImperativeHandle(ref, () => ({ close: handleClose }));

  // Mango itself closed, by the cross above this window's: kept too, then it closes
  const closeRef = useRef(handleClose);
  closeRef.current = handleClose;
  useEffect(() => {
    api.settingsToKeep(true).catch(() => {});
  }, [draft]);
  useEffect(() => {
    const off = api.onKeepSettings(async () => {
      if (await closeRef.current()) api.closeAgain().catch(() => {});
    });
    return () => {
      api.settingsToKeep(false).catch(() => {});
      off.then((stop) => stop()).catch(() => {});
    };
  }, []);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-5 bg-black/65 backdrop-blur-sm"
      {...closeOnBackdrop(handleClose)}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-modal-title"
        tabIndex={-1}
        className={`w-full ${
          activeTab === "general" ? "max-w-2xl" : "max-w-5xl"
        } max-h-[88vh] rounded-3xl overflow-hidden flex flex-col animate-modal shadow-2xl transition-all duration-200`}
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <SettingsHeader
          lang={lang}
          activeTab={activeTab}
          setActiveTab={setActiveTab}
          activeGfxCount={activeGfxCount}
          onClose={handleClose}
        />

        {/* A tab opens at its top, wherever the one before was scrolled to */}
        <div key={activeTab} className="p-6 overflow-y-auto mango-scroll flex-1 space-y-6">
          {activeTab === "graphics" ? (
            <GraphicsView
              lang={lang}
              graphics={config.global_graphics}
              onChangeGraphics={onChangeGlobalGraphics}
              onApplyAll={onApplyGlobalGraphicsAll}
              onToggleGameGlobal={onToggleGameGlobalGraphics}
              customPresets={config.custom_graphics_presets ?? []}
              onSaveCustomPresets={(next) =>
                onLater((now) => ({ ...now, custom_graphics_presets: next }))
              }
              dlss5Status={dlss5Status}
              dlss5BusyAction={dlss5BusyAction}
              dlss5Notes={dlss5Notes}
              onRefreshDlss5={refreshDlss5}
              onImportDlss5File={handleImportDlss5File}
              onImportDlss5Folder={handleImportDlss5Folder}
              onImportDlss5Paths={handleImportDlss5Paths}
              onDlss5Status={handleDlss5Status}
              emulatorSettings={mergeEmulatorSettings(config.emulator_settings)}
              emulatedConsoles={config.emulated_consoles}
              onSaveEmulatorSettings={onSaveEmulatorSettings}
              onClearDlss5={handleClearDlss5}
              onToast={onToast}
              libraryVersion={libraryVersion}
              embedded
            />
          ) : activeTab === "emulators" ? (
            <EmulatorsView
              lang={lang}
              settings={mergeEmulatorSettings(config.emulator_settings)}
              globalGraphics={config.global_graphics}
              selectedPlatform={selectedEmuPlatform}
              onSelectPlatform={setSelectedEmuPlatform}
              dlss5Status={dlss5Status}
              onSaveSettings={onSaveEmulatorSettings}
              onOpenGraphicsTab={() => setActiveTab("graphics")}
              onToast={onToast}
            />
          ) : (
            <>
              {/* The consoles shown: recomps, and emulation where Mango has an engine */}
              <ConsolesSection lang={lang} draft={draft} setDraft={setDraft} />

              {/* Scan directories + Auto-Discover across drives */}
              <ScanDirsSection
                lang={lang}
                draft={draft}
                scanned={config.scan_dirs}
                library={library}
                discovering={discovering}
                discovered={discovered}
                onDiscoverDrives={handleDiscoverDrives}
                onAddScanDir={() => handlePickFolder("scan_dirs", "set.pickScanDir")}
                onAddDiscovered={(dir) => addFolder("scan_dirs", dir)}
                onRemoveScanDir={(dir) => handleRemoveFolder("scan_dirs", dir)}
                onRestoreRemoved={onRestoreRemoved}
              />

              {/* Dump folders, searched (subfolders included) by the prepare wizard */}
              <DumpDirsSection
                lang={lang}
                draft={draft}
                onAddDumpDir={() => handlePickFolder("dump_dirs", "set.pickDumpDir")}
                onRemoveDumpDir={(dir) => handleRemoveFolder("dump_dirs", dir)}
              />

              {/* Default Install Dir */}
              <DefaultInstallSection
                lang={lang}
                draft={draft}
                setDraft={setDraft}
                onPickDefaultInstall={handlePickDefaultInstall}
              />

              {/* Remote Catalog URL */}
              <CatalogUrlSection lang={lang} draft={draft} setDraft={setDraft} />

              {/* Covers & Artwork (Built-in Keyless Nintendo eShop + Optional SteamGridDB) */}
              <ArtworkSection
                lang={lang}
                draft={draft}
                setDraft={setDraft}
                fetchingArtwork={fetchingArtwork}
                onFetchArtworkNow={onFetchArtworkNow}
                onToast={onToast}
              />

              {/* Language, Controller & Interface */}
              <PreferencesSection
                lang={lang}
                draft={draft}
                setDraft={setDraft}
                onBeforeExport={flushDraft}
                onProfileImported={(res) => {
                  const nextDraft: MangoConfig = {
                    ...res.config,
                    scan_dirs: [...res.config.scan_dirs],
                    dump_dirs: [...(res.config.dump_dirs ?? [])],
                    language: resolveLang(res.config.language),
                    catalog_url: res.config.catalog_url || "",
                  };
                  setDraft(nextDraft);
                  setOpened(nextDraft);
                  onProfileImported?.(res);
                }}
                onToast={onToast}
              />

              {/* System / Portable Environment Strip */}
              {sysDiag && <SystemStrip lang={lang} sysDiag={sysDiag} />}
            </>
          )}
        </div>

        <div
          className="px-6 py-4 flex justify-end gap-2.5 shrink-0"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <button
            type="button"
            onClick={() => {
              if (activeTab !== "general") {
                handleClose();
              } else if (!savingRef.current) {
                goneRef.current = "given up";
                onClose();
              }
            }}
            className="px-5 py-2 rounded-2xl text-xs font-bold cursor-pointer"
            style={{
              background: "var(--bg-canvas)",
              color: "var(--text-secondary)",
            }}
          >
            {/* Graphics and emulator choices are saved as they are made */}
            {t(lang, activeTab !== "general" ? "common.close" : "set.cancel")}
          </button>
          {activeTab === "general" && (
            <button
              type="button"
              onClick={() => {
                sounds.confirm();
                handleClose();
              }}
              className="px-6 py-2 rounded-2xl text-xs font-bold text-white cursor-pointer"
              style={{
                background:
                  "var(--accent-gradient)",
              }}
            >
              {t(lang, "set.save")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
