import React, { useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  Cloud,
  Download,
  ExternalLink,
  FolderPlus,
  Gamepad2,
  Globe,
  HardDrive,
  KeyRound,
  Loader2,
  Radar,
  RefreshCw,
  Settings,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { useDialog } from "../lib/dialog";
import { formatBackendError, resolveLang, t } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type {
  DiscoveredFolder,
  GameEntry,
  GlobalGraphicsConfig,
  MangoConfig,
  SystemDiagnostics,
} from "../types/mango";
import { countActiveGraphicsOverrides } from "../lib/graphics";
import { GraphicsView } from "./GraphicsView";

export type SettingsTab = "general" | "graphics";

interface SettingsModalProps {
  config: MangoConfig;
  initialTab?: SettingsTab;
  library: GameEntry[];
  libraryVersion: number;
  fetchingArtwork: boolean;
  onClose: () => void;
  onSave: (cfg: MangoConfig, rescan?: boolean, fetchArtwork?: boolean) => void;
  onFetchArtworkNow: (
    cfg: MangoConfig,
    force: boolean,
    provider: "auto" | "nintendo" | "steamgriddb"
  ) => void;
  onChangeGlobalGraphics: (next: GlobalGraphicsConfig) => void;
  onApplyGlobalGraphicsAll: (cfg: GlobalGraphicsConfig) => Promise<void>;
  onToggleGameGlobalGraphics: (gameId: string, enabled: boolean) => Promise<void>;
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

  const countGamesInDir = (dir: string) => {
    const norm = dir.trim().replace(/[\\/]+$/, "").toLowerCase();
    return library.filter((g) => {
      if (g.hidden) return false;
      const gdir = g.install_dir.trim().replace(/[\\/]+$/, "").toLowerCase();
      return gdir === norm || gdir.startsWith(norm + "\\") || gdir.startsWith(norm + "/");
    }).length;
  };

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

  const handleSubmit = () => {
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
    onSave(mergedDraft, dirsChanged, keyChanged);
    onClose();
  };

  const hasKey = draft.steamgriddb_api_key.trim().length > 0;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-5 bg-black/65 backdrop-blur-sm"
      onClick={onClose}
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
        <div
          className="px-6 py-4 flex flex-wrap items-center justify-between gap-3 shrink-0"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-4">
            <h2 id="settings-modal-title" className="text-lg font-extrabold">
              {t(lang, "set.title")}
            </h2>
            <div
              className="flex p-1 rounded-full gap-1"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <button
                type="button"
                onClick={() => {
                  sounds.tick();
                  setActiveTab("general");
                }}
                className="px-3.5 py-1 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all"
                style={
                  activeTab === "general"
                    ? {
                        background:
                          "var(--accent-gradient)",
                        color: "#fff",
                      }
                    : { color: "var(--text-secondary)" }
                }
              >
                <Settings className="w-3.5 h-3.5" />
                <span>{t(lang, "set.tabGeneral")}</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  sounds.tick();
                  setActiveTab("graphics");
                }}
                className="px-3.5 py-1 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all"
                style={
                  activeTab === "graphics"
                    ? {
                        background:
                          "var(--accent-gradient)",
                        color: "#fff",
                      }
                    : { color: "var(--text-secondary)" }
                }
              >
                <SlidersHorizontal className="w-3.5 h-3.5" />
                <span>{t(lang, "set.tabGraphics")}</span>
                {activeGfxCount > 0 && (
                  <span
                    className="px-1.5 py-0.2 rounded-full text-[10px] font-bold"
                    style={
                      activeTab === "graphics"
                        ? { background: "rgba(255,255,255,0.25)", color: "#fff" }
                        : { background: "rgba(255,107,74,0.2)", color: "var(--accent-text)" }
                    }
                  >
                    {activeGfxCount}
                  </span>
                )}
              </button>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            title={t(lang, "common.close")}
            aria-label={t(lang, "common.close")}
            className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-6 overflow-y-auto mango-scroll flex-1 space-y-6">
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
          {/* Scan directories + Auto-Discover across drives */}
          <section className="space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h3 className="text-sm font-bold">
                  {t(lang, "set.scanDirsTitle")}
                </h3>
                <p className="text-xs" style={{ color: "var(--text-muted)" }}>
                  {t(lang, "set.scanDirsDesc")}
                </p>
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleDiscoverDrives}
                  disabled={discovering}
                  className="px-3 py-1.5 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-strong)",
                    color: "var(--text-primary)",
                  }}
                >
                  {discovering ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--info)]" />
                  ) : (
                    <Radar className="w-3.5 h-3.5 text-[var(--info)]" />
                  )}
                  <span>
                    {discovering
                      ? t(lang, "set.discovering")
                      : t(lang, "set.discoverDrives")}
                  </span>
                </button>
                <button
                  onClick={handleAddScanDir}
                  className="px-3.5 py-1.5 rounded-full text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer"
                  style={{ background: "var(--accent-solid)" }}
                >
                  <FolderPlus className="w-3.5 h-3.5" />
                  <span>{t(lang, "set.addDir")}</span>
                </button>
              </div>
            </div>

            {discovered && (
              <div
                className="rounded-2xl p-3 space-y-2"
                style={{
                  background: "rgba(56, 189, 248, 0.08)",
                  border: "1px solid rgba(56, 189, 248, 0.25)",
                }}
              >
                <div className="text-xs font-bold text-[var(--info)]">
                  {discovered.length > 0
                    ? t(lang, "set.discoveredTitle")
                    : t(lang, "set.discoveredNone")}
                </div>
                {discovered.map((f) => {
                  const isAdded = draft.scan_dirs.some(
                    (d) => d.toLowerCase() === f.path.toLowerCase()
                  );
                  return (
                    <div
                      key={f.path}
                      className="flex items-center justify-between gap-2 px-3 py-2 rounded-xl"
                      style={{ background: "var(--bg-canvas)" }}
                    >
                      <div className="min-w-0">
                        <div className="text-xs font-mono truncate select-text">
                          {f.path}
                        </div>
                        <div
                          className="text-[10px] truncate"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {t(lang, "set.gamesInDir", { count: f.game_count })} ·{" "}
                          {f.sample_games.join(", ")}
                        </div>
                      </div>
                      <button
                        type="button"
                        disabled={isAdded}
                        onClick={() => handleAddDiscovered(f.path)}
                        className="px-3 py-1 rounded-full text-[11px] font-bold cursor-pointer shrink-0 disabled:opacity-50"
                        style={
                          isAdded
                            ? {
                                background: "rgba(34,197,94,0.15)",
                                color: "var(--success)",
                              }
                            : {
                                background: "var(--accent-solid)",
                                color: "#fff",
                              }
                        }
                      >
                        {isAdded
                          ? t(lang, "set.alreadyAdded")
                          : t(lang, "set.add")}
                      </button>
                    </div>
                  );
                })}
              </div>
            )}

            <div className="space-y-2">
              {draft.scan_dirs.length === 0 && (
                <div
                  className="rounded-2xl p-4 text-xs text-center"
                  style={{
                    background: "var(--bg-canvas)",
                    color: "var(--text-muted)",
                  }}
                >
                  {t(lang, "set.noDirs")} <code>D:\Games\Recomps</code>.
                </div>
              )}
              {draft.scan_dirs.map((dir) => {
                const count = countGamesInDir(dir);
                return (
                  <div
                    key={dir}
                    className="flex items-center justify-between gap-3 px-4 py-2.5 rounded-2xl"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      <span className="text-xs font-mono truncate select-text">
                        {dir}
                      </span>
                      <span
                        className="px-2 py-0.5 rounded-full text-[10px] font-semibold shrink-0"
                        style={{
                          background: "var(--bg-surface)",
                          color: "var(--text-muted)",
                        }}
                      >
                        {t(lang, "set.gamesInDir", { count })}
                      </span>
                    </div>
                    <button
                      type="button"
                      onClick={() => handleRemoveScanDir(dir)}
                      title={t(lang, "drawer.removeBtn")}
                      aria-label={t(lang, "drawer.removeBtn")}
                      className="p-1.5 rounded-xl text-[var(--danger)] hover:bg-red-500/15 cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                );
              })}
            </div>
          </section>

          {/* Dump folders, searched (subfolders included) by the prepare wizard */}
          <section className="space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="min-w-0 flex-1">
                <h3 className="text-sm font-bold">
                  {t(lang, "set.dumpDirsTitle")}
                </h3>
                <p className="text-xs" style={{ color: "var(--text-muted)" }}>
                  {t(lang, "set.dumpDirsDesc")}
                </p>
              </div>
              <button
                type="button"
                onClick={handleAddDumpDir}
                className="px-3.5 py-1.5 rounded-full text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer shrink-0"
                style={{ background: "var(--accent-solid)" }}
              >
                <FolderPlus className="w-3.5 h-3.5" />
                <span>{t(lang, "set.addDir")}</span>
              </button>
            </div>

            <div className="space-y-2">
              {draft.dump_dirs.length === 0 && (
                <div
                  className="rounded-2xl p-4 text-xs text-center"
                  style={{
                    background: "var(--bg-canvas)",
                    color: "var(--text-muted)",
                  }}
                >
                  {t(lang, "set.noDumpDirs")} <code>D:\Dumps</code>.
                </div>
              )}
              {draft.dump_dirs.map((dir) => (
                <div
                  key={dir}
                  className="flex items-center justify-between gap-3 px-4 py-2.5 rounded-2xl"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <span className="text-xs font-mono truncate select-text">
                    {dir}
                  </span>
                  <button
                    type="button"
                    onClick={() => handleRemoveDumpDir(dir)}
                    title={t(lang, "drawer.removeBtn")}
                    aria-label={t(lang, "drawer.removeBtn")}
                    className="p-1.5 rounded-xl text-[var(--danger)] hover:bg-red-500/15 cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))}
            </div>

            {/* N64 ROMs of these folders in the library, played through the emulator */}
            <label
              className="flex items-center justify-between gap-3 px-4 py-2.5 rounded-2xl text-xs font-semibold cursor-pointer"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <span className="min-w-0">
                <span className="block">{t(lang, "set.n64Emulation")}</span>
                <span
                  className="block font-normal"
                  style={{ color: "var(--text-muted)" }}
                >
                  {t(lang, "set.n64EmulationDesc", { engine: "gopher64" })}
                </span>
              </span>
              <input
                type="checkbox"
                checked={draft.n64_emulation ?? false}
                onChange={(e) =>
                  setDraft({ ...draft, n64_emulation: e.target.checked })
                }
                className="accent-[#FF6B4A] w-4 h-4 shrink-0"
              />
            </label>
          </section>

          {/* Default Install Dir */}
          <section className="space-y-2">
            <h3 className="text-sm font-bold">
              {t(lang, "set.defaultInstallTitle")}
            </h3>
            <p className="text-xs" style={{ color: "var(--text-muted)" }}>
              {t(lang, "set.defaultInstallDesc")}
            </p>
            <div className="flex gap-2">
              <input
                value={draft.default_install_dir}
                onChange={(e) =>
                  setDraft({ ...draft, default_install_dir: e.target.value })
                }
                className="flex-1 px-3.5 py-2 rounded-2xl text-xs font-mono outline-none"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              />
              <button
                onClick={handlePickDefaultInstall}
                className="px-4 py-2 rounded-2xl text-xs font-bold cursor-pointer"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-strong)",
                }}
              >
                {t(lang, "set.browse")}
              </button>
            </div>
          </section>

          {/* Remote Catalog URL */}
          <section className="space-y-2">
            <h3 className="text-sm font-bold flex items-center gap-1.5">
              <Cloud className="w-4 h-4 text-[var(--info)]" />
              <span>{t(lang, "set.catalogUrlTitle")}</span>
            </h3>
            <p className="text-xs" style={{ color: "var(--text-muted)" }}>
              {t(lang, "set.catalogUrlDesc")}
            </p>
            <input
              value={draft.catalog_url}
              onChange={(e) =>
                setDraft({ ...draft, catalog_url: e.target.value })
              }
              placeholder={t(lang, "cat.remoteUrlPlaceholder")}
              className="w-full px-3.5 py-2 rounded-2xl text-xs font-mono outline-none"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            />
          </section>

          {/* Covers & Artwork (Built-in Keyless Nintendo eShop + Optional SteamGridDB) */}
          <section className="space-y-2.5">
            <h3 className="text-sm font-bold flex items-center gap-1.5">
              <KeyRound className="w-4 h-4 text-[var(--accent-text)]" />
              <span>{t(lang, "set.sgdbTitle")}</span>
            </h3>

            <div className="rounded-2xl px-3.5 py-2.5 bg-emerald-500/10 border border-emerald-500/25 text-[var(--success)] text-xs font-semibold flex items-center gap-2">
              <CheckCircle2 className="w-4 h-4 shrink-0" />
              <span>{t(lang, "set.nintendoBuiltIn")}</span>
            </div>

            <div className="flex flex-wrap gap-2 pt-0.5">
              <button
                type="button"
                disabled={fetchingArtwork}
                onClick={() => onFetchArtworkNow(draft, false, "auto")}
                className="px-3.5 py-2 rounded-xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-40"
                style={{
                  background: "var(--info-gradient)",
                }}
              >
                {fetchingArtwork ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Download className="w-3.5 h-3.5" />
                )}
                <span>
                  {fetchingArtwork
                    ? t(lang, "set.fetching")
                    : t(lang, "set.fetchMissing")}
                </span>
              </button>

              <button
                type="button"
                disabled={fetchingArtwork}
                onClick={() => onFetchArtworkNow(draft, true, "nintendo")}
                className="px-3.5 py-2 rounded-xl text-xs font-semibold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-40"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-strong)",
                  color: "var(--text-primary)",
                }}
              >
                <RefreshCw
                  className={`w-3.5 h-3.5 ${fetchingArtwork ? "animate-spin" : ""}`}
                />
                <span>{t(lang, "set.fetchAllNintendo")}</span>
              </button>

              {hasKey && (
                <button
                  type="button"
                  disabled={fetchingArtwork}
                  onClick={() => onFetchArtworkNow(draft, true, "steamgriddb")}
                  className="px-3.5 py-2 rounded-xl text-xs font-semibold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-40"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-strong)",
                    color: "var(--text-secondary)",
                  }}
                >
                  <RefreshCw
                    className={`w-3.5 h-3.5 ${fetchingArtwork ? "animate-spin" : ""}`}
                  />
                  <span>{t(lang, "set.fetchAll")}</span>
                </button>
              )}
            </div>

            <div className="pt-1 space-y-1.5">
              <div className="flex items-center justify-between">
                <span
                  className="text-xs font-semibold"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {t(lang, "set.sgdbOptional")}
                </span>
                <button
                  type="button"
                  onClick={() =>
                    api
                      .openExternalUrl(
                        "https://www.steamgriddb.com/profile/preferences/api"
                      )
                      .catch((e) => onToast(formatBackendError(lang, e)))
                  }
                  className="text-xs text-[var(--info)] font-semibold flex items-center gap-1 hover:underline cursor-pointer"
                >
                  <span>{t(lang, "set.sgdbGetKey")}</span>
                  <ExternalLink className="w-3 h-3" />
                </button>
              </div>
              <input
                type="password"
                value={draft.steamgriddb_api_key}
                onChange={(e) =>
                  setDraft({ ...draft, steamgriddb_api_key: e.target.value })
                }
                placeholder={t(lang, "set.sgdbPlaceholder")}
                className="w-full px-3.5 py-2 rounded-2xl text-xs font-mono outline-none"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              />
              <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                {t(lang, "set.sgdbAutoHint")}
              </p>
            </div>
          </section>

          {/* Language, Controller & Interface */}
          <section className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <div
              className="rounded-2xl p-4 space-y-2.5"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="text-xs font-bold flex items-center gap-1.5">
                <Globe className="w-4 h-4 text-[var(--info)]" />
                <span>{t(lang, "set.language")}</span>
              </div>
              <div className="flex gap-2">
                {[
                  { id: "fr", label: "Français" },
                  { id: "en", label: "English" },
                ].map((opt) => (
                  <button
                    key={opt.id}
                    onClick={() => {
                      sounds.tick();
                      setDraft({ ...draft, language: opt.id });
                    }}
                    className="flex-1 py-1.5 px-2.5 rounded-xl text-xs font-semibold cursor-pointer"
                    style={
                      lang === opt.id
                        ? { background: "var(--accent-solid)", color: "#fff" }
                        : {
                            background: "var(--bg-surface)",
                            color: "var(--text-secondary)",
                          }
                    }
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </div>

            <div
              className="rounded-2xl p-4 space-y-2.5"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="text-xs font-bold flex items-center gap-1.5">
                <Gamepad2 className="w-4 h-4 text-[var(--teal)]" />
                <span>{t(lang, "set.controllerLayout")}</span>
              </div>
              <div className="flex gap-2">
                {[
                  { id: "nintendo", label: t(lang, "set.layoutNintendo") },
                  { id: "xbox", label: t(lang, "set.layoutXbox") },
                ].map((opt) => (
                  <button
                    key={opt.id}
                    onClick={() =>
                      setDraft({ ...draft, controller_layout: opt.id })
                    }
                    className="flex-1 py-1.5 px-2.5 rounded-xl text-xs font-semibold cursor-pointer"
                    style={
                      draft.controller_layout === opt.id
                        ? { background: "var(--accent-solid)", color: "#fff" }
                        : {
                            background: "var(--bg-surface)",
                            color: "var(--text-secondary)",
                          }
                    }
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </div>

            <div
              className="sm:col-span-2 rounded-2xl p-4 grid grid-cols-1 sm:grid-cols-2 gap-3"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <label className="flex items-center justify-between text-xs font-semibold cursor-pointer">
                <span>{t(lang, "set.uiSounds")}</span>
                <input
                  type="checkbox"
                  checked={draft.sounds_enabled}
                  onChange={(e) =>
                    setDraft({ ...draft, sounds_enabled: e.target.checked })
                  }
                  className="accent-[#FF6B4A] w-4 h-4"
                />
              </label>
              <label className="flex items-center justify-between text-xs font-semibold cursor-pointer">
                <span>{t(lang, "set.minimizeOnLaunch")}</span>
                <input
                  type="checkbox"
                  checked={draft.minimize_on_launch}
                  onChange={(e) =>
                    setDraft({ ...draft, minimize_on_launch: e.target.checked })
                  }
                  className="accent-[#FF6B4A] w-4 h-4"
                />
              </label>
              <label className="sm:col-span-2 flex items-center justify-between text-xs font-semibold cursor-pointer pt-1 border-t" style={{ borderColor: "var(--border-subtle)" }}>
                <span>{t(lang, "set.showUnprepared")}</span>
                <input
                  type="checkbox"
                  checked={draft.show_unprepared ?? true}
                  onChange={(e) =>
                    setDraft({ ...draft, show_unprepared: e.target.checked })
                  }
                  className="accent-[#FF6B4A] w-4 h-4"
                />
              </label>
            </div>
          </section>

          {/* System / Portable Environment Strip */}
          {sysDiag && (
            <section
              className="rounded-2xl p-3.5 space-y-1.5 text-[11px]"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <div className="flex items-center justify-between font-bold">
                <span className="flex items-center gap-1.5">
                  <HardDrive className="w-3.5 h-3.5 text-[var(--info)]" />
                  {t(lang, "set.systemStrip")} · v{sysDiag.mango_version}
                </span>
                <span
                  className="px-2 py-0.5 rounded-full text-[10px]"
                  style={{
                    background: sysDiag.portable_mode
                      ? "rgba(56,189,248,0.16)"
                      : "var(--bg-surface)",
                    color: sysDiag.portable_mode
                      ? "var(--info)"
                      : "var(--text-muted)",
                  }}
                >
                  {sysDiag.portable_mode
                    ? t(lang, "set.portableMode")
                    : t(lang, "set.standardMode")}
                </span>
              </div>
              <div className="font-mono truncate opacity-75 select-text">
                {sysDiag.data_dir}
              </div>
              {sysDiag.gpus.length > 0 && (
                <div className="truncate opacity-80">
                  GPU: {sysDiag.gpus[0].name} ({sysDiag.gpus[0].driver_version}) ·{" "}
                  Vulkan {sysDiag.vulkan_present ? "✓" : "✕"} · VC++{" "}
                  {sysDiag.vcredist_present ? "✓" : "✕"}
                </div>
              )}
            </section>
          )}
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
            {t(lang, "set.cancel")}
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
