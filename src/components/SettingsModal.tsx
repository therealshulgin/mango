import React, { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { resolveLang, t } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type {
  DiscoveredFolder,
  GameEntry,
  GlobalGraphicsConfig,
  MangoConfig,
  SystemDiagnostics,
} from "../types/mango";
import type { PersistConfig } from "../hooks/useSettingsActions";
import { countActiveGraphicsOverrides } from "../lib/graphics";
import { GraphicsView } from "./GraphicsView";
import { ArtworkSection } from "./settings/ArtworkSection";
import { CatalogUrlSection } from "./settings/CatalogUrlSection";
import { ConsolesSection } from "./settings/ConsolesSection";
import { DefaultInstallSection } from "./settings/DefaultInstallSection";
import { DumpDirsSection } from "./settings/DumpDirsSection";
import { PreferencesSection } from "./settings/PreferencesSection";
import { ScanDirsSection } from "./settings/ScanDirsSection";
import { SettingsHeader } from "./settings/SettingsHeader";
import { SystemStrip } from "./settings/SystemStrip";

export type SettingsTab = "general" | "graphics";

interface SettingsModalProps {
  config: MangoConfig;
  initialTab?: SettingsTab;
  library: GameEntry[];
  libraryVersion: number;
  fetchingArtwork: boolean;
  onClose: () => void;
  onSave: PersistConfig;
  onFetchArtworkNow: (
    cfg: MangoConfig,
    force: boolean,
    provider: "auto" | "nintendo" | "steamgriddb"
  ) => void;
  onChangeGlobalGraphics: (next: GlobalGraphicsConfig) => void;
  onApplyGlobalGraphicsAll: (cfg: GlobalGraphicsConfig) => Promise<void>;
  onToggleGameGlobalGraphics: (gameId: string, enabled: boolean) => Promise<void>;
  onRestoreRemoved: () => void;
  onToast: (msg: string) => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  config,
  initialTab = "general",
  library,
  libraryVersion,
  fetchingArtwork,
  onClose,
  onSave,
  onFetchArtworkNow,
  onChangeGlobalGraphics,
  onApplyGlobalGraphicsAll,
  onToggleGameGlobalGraphics,
  onRestoreRemoved,
  onToast,
}) => {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  useDialog(dialogRef);

  const [activeTab, setActiveTab] = useState<SettingsTab>(initialTab);
  const [draft, setDraft] = useState<MangoConfig>({
    ...config,
    scan_dirs: [...config.scan_dirs],
    dump_dirs: [...(config.dump_dirs ?? [])],
    language: resolveLang(config.language),
    catalog_url: config.catalog_url || "",
  });

  const [discovering, setDiscovering] = useState(false);
  const [discovered, setDiscovered] = useState<DiscoveredFolder[] | null>(null);
  const [sysDiag, setSysDiag] = useState<SystemDiagnostics | null>(null);

  const lang = resolveLang(draft.language);
  const activeGfxCount = countActiveGraphicsOverrides(config.global_graphics);

  useEffect(() => {
    setActiveTab(initialTab);
  }, [initialTab]);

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

  const handleAddScanDir = async () => {
    const dir = await api.pickFolder(t(lang, "set.pickScanDir"));
    if (!dir) return;
    if (!draft.scan_dirs.includes(dir)) {
      sounds.tick();
      setDraft({ ...draft, scan_dirs: [...draft.scan_dirs, dir] });
    }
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

  const handleAddDiscovered = (folderPath: string) => {
    if (!draft.scan_dirs.some((d) => d.toLowerCase() === folderPath.toLowerCase())) {
      sounds.confirm();
      setDraft({ ...draft, scan_dirs: [...draft.scan_dirs, folderPath] });
    }
  };

  const handleRemoveScanDir = (dir: string) => {
    sounds.back();
    setDraft({
      ...draft,
      scan_dirs: draft.scan_dirs.filter((d) => d !== dir),
    });
  };

  const handleAddDumpDir = async () => {
    const dir = await api.pickFolder(t(lang, "set.pickDumpDir"));
    if (!dir) return;
    if (!draft.dump_dirs.some((d) => d.toLowerCase() === dir.toLowerCase())) {
      sounds.tick();
      setDraft((prev) => ({ ...prev, dump_dirs: [...prev.dump_dirs, dir] }));
    }
  };

  const handleRemoveDumpDir = (dir: string) => {
    sounds.back();
    setDraft((prev) => ({
      ...prev,
      dump_dirs: prev.dump_dirs.filter((d) => d !== dir),
    }));
  };

  const handlePickDefaultInstall = async () => {
    const dir = await api.pickFolder(t(lang, "set.pickDefaultInstall"));
    if (dir) {
      sounds.tick();
      setDraft({ ...draft, default_install_dir: dir });
    }
  };

  const handleSubmit = async () => {
    sounds.confirm();
    const dirsChanged =
      JSON.stringify(draft.scan_dirs) !== JSON.stringify(config.scan_dirs);
    const keyChanged =
      draft.steamgriddb_api_key.trim() !== config.steamgriddb_api_key.trim() &&
      draft.steamgriddb_api_key.trim().length > 0;
    const mergedDraft: MangoConfig = {
      ...draft,
      global_graphics: config.global_graphics,
    };
    // Refused (the address of a catalog that is not https): the window stays, to correct it
    if (await onSave(mergedDraft, dirsChanged, keyChanged)) onClose();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-5 bg-black/65 backdrop-blur-sm"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-modal-title"
        tabIndex={-1}
        className={`w-full ${
          activeTab === "graphics" ? "max-w-5xl" : "max-w-2xl"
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
          onClose={onClose}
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
              onToast={onToast}
              libraryVersion={libraryVersion}
              embedded
            />
          ) : (
            <>
              {/* The consoles shown: recomps, and emulation where Mango has an engine */}
              <ConsolesSection lang={lang} draft={draft} setDraft={setDraft} />

              {/* Scan directories + Auto-Discover across drives */}
              <ScanDirsSection
                lang={lang}
                draft={draft}
                library={library}
                discovering={discovering}
                discovered={discovered}
                onDiscoverDrives={handleDiscoverDrives}
                onAddScanDir={handleAddScanDir}
                onAddDiscovered={handleAddDiscovered}
                onRemoveScanDir={handleRemoveScanDir}
                onRestoreRemoved={onRestoreRemoved}
              />

              {/* Dump folders, searched (subfolders included) by the prepare wizard */}
              <DumpDirsSection
                lang={lang}
                draft={draft}
                onAddDumpDir={handleAddDumpDir}
                onRemoveDumpDir={handleRemoveDumpDir}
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
              <PreferencesSection lang={lang} draft={draft} setDraft={setDraft} />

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
            onClick={onClose}
            className="px-5 py-2 rounded-2xl text-xs font-bold cursor-pointer"
            style={{
              background: "var(--bg-canvas)",
              color: "var(--text-secondary)",
            }}
          >
            {/* A graphics choice is saved as it is made: nothing to cancel there */}
            {t(lang, activeTab === "graphics" ? "common.close" : "set.cancel")}
          </button>
          {activeTab === "general" && (
            <button
              onClick={handleSubmit}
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
