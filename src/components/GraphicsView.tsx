import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { BookmarkPlus, Check, Loader2, RotateCcw, X, Zap } from "lucide-react";
import { api } from "../lib/api";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type {
  CustomGraphicsPreset,
  Dlss5Status,
  EmulatorSettingsConfig,
  GameGraphicsPreview,
  GlobalGraphicsConfig,
  RuntimeOverview,
} from "../types/mango";
import {
  DEFAULT_GLOBAL_GRAPHICS,
  GRAPHICS_PRESETS,
  countActiveGraphicsOverrides,
  type GraphicsPreset,
} from "../lib/graphics";
import type { Platform } from "../lib/platforms";
import { LINUX } from "../lib/system";
import { Dlss5VaultCard, type Dlss5BusyAction } from "./graphics/Dlss5VaultCard";
import { GameCompatibilityPanel } from "./graphics/GameCompatibilityPanel";
import { RuntimeVaultCard } from "./graphics/RuntimeVaultCard";
import { SETTING_GROUPS } from "./graphics/settingGroups";

interface GraphicsViewProps {
  lang: Lang;
  graphics: GlobalGraphicsConfig;
  onChangeGraphics: (next: GlobalGraphicsConfig) => void;
  onApplyAll: (cfg: GlobalGraphicsConfig) => Promise<void>;
  onToggleGameGlobal: (gameId: string, enabled: boolean) => Promise<void>;
  customPresets?: CustomGraphicsPreset[];
  onSaveCustomPresets?: (next: CustomGraphicsPreset[]) => void;
  dlss5Status?: Dlss5Status | null;
  dlss5BusyAction?: Dlss5BusyAction;
  onRefreshDlss5?: () => void;
  onImportDlss5File?: () => void;
  onImportDlss5Folder?: () => void;
  onClearDlss5?: () => void;
  /** Files or folders dropped on the DLSS 5 card */
  onImportDlss5Paths?: (paths: string[]) => void;
  /** The vault as it is after one of its add-ons was switched */
  onDlss5Status?: (next: Dlss5Status) => void;
  /** The emulators' settings and the consoles whose emulation is on: the DLSS 5 card's switches */
  emulatorSettings?: EmulatorSettingsConfig;
  emulatedConsoles?: string[];
  onSaveEmulatorSettings?: (next: EmulatorSettingsConfig, console?: Platform) => Promise<boolean>;
  /** What the last DLSS 5 import could not open or keep */
  dlss5Notes?: string[];
  onToast: (msg: string) => void;
  libraryVersion: number;
  embedded?: boolean;
}

export const GraphicsView: React.FC<GraphicsViewProps> = ({
  lang,
  graphics,
  onChangeGraphics,
  onApplyAll,
  onToggleGameGlobal,
  customPresets = [],
  onSaveCustomPresets,
  dlss5Status,
  dlss5BusyAction = null,
  onRefreshDlss5,
  onImportDlss5File,
  onImportDlss5Folder,
  onClearDlss5,
  onImportDlss5Paths,
  onDlss5Status,
  emulatorSettings,
  emulatedConsoles,
  onSaveEmulatorSettings,
  dlss5Notes,
  onToast,
  libraryVersion,
  embedded = false,
}) => {
  const [previews, setPreviews] = useState<GameGraphicsPreview[]>([]);
  const [runtimes, setRuntimes] = useState<RuntimeOverview | null>(null);
  const [applying, setApplying] = useState(false);
  const [rtBusy, setRtBusy] = useState(false);
  const [savingPreset, setSavingPreset] = useState(false);
  const [presetName, setPresetName] = useState("");
  const rtSeqRef = useRef(0);

  const activeCount = useMemo(
    () => countActiveGraphicsOverrides(graphics),
    [graphics]
  );

  const loadRuntimes = useCallback(() => {
    const seq = ++rtSeqRef.current;
    api
      .inspectRuntimes()
      .then((rt) => {
        if (seq === rtSeqRef.current) setRuntimes(rt);
      })
      .catch(() => {});
  }, []);

  // Live per-game INI preview when graphics options or library change
  useEffect(() => {
    let cancelled = false;
    api
      .previewGlobalGraphics(graphics)
      .then((list) => {
        if (!cancelled) setPreviews(list);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [graphics, libraryVersion]);

  // DLL runtime inspection when the library changes (Windows only)
  useEffect(() => {
    if (!LINUX) {
      loadRuntimes();
    }
  }, [libraryVersion, loadRuntimes]);

  const setField = (field: keyof GlobalGraphicsConfig, val: string) => {
    if (graphics[field] === val) return;
    sounds.tick();
    onChangeGraphics({ ...graphics, [field]: val });
  };

  const handleReset = () => {
    sounds.back();
    onChangeGraphics({ ...DEFAULT_GLOBAL_GRAPHICS });
  };

  const handleApplyPreset = (preset: GraphicsPreset) => {
    sounds.confirm();
    // Preserve language, button prompts & audio choices when applying a visual preset (except full reset)
    const next: GlobalGraphicsConfig =
      preset.id === "game"
        ? { ...DEFAULT_GLOBAL_GRAPHICS }
        : {
            ...DEFAULT_GLOBAL_GRAPHICS,
            game_language: graphics.game_language || "game",
            button_prompts: graphics.button_prompts || "game",
            audio_channels: graphics.audio_channels || "game",
            ...preset.patch,
          };
    onChangeGraphics(next);
    onToast(t(lang, "gfx.presetApplied", { name: t(lang, preset.labelKey) }));
  };

  const handleSaveCustomPreset = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = presetName.trim().slice(0, 36);
    if (!trimmed || !onSaveCustomPresets) return;
    sounds.confirm();
    const slug =
      trimmed
        .normalize("NFD")
        .replace(/[\u0300-\u036f]/g, "")
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-+|-+$/g, "") || "preset";
    const id = `custom-${slug}-${Date.now().toString(36)}`;
    onSaveCustomPresets([
      ...customPresets,
      { id, name: trimmed, graphics: { ...graphics } },
    ]);
    setPresetName("");
    setSavingPreset(false);
    onToast(t(lang, "gfx.presetSaved", { name: trimmed }));
  };

  const handleApply = async () => {
    sounds.confirm();
    setApplying(true);
    try {
      await onApplyAll(graphics);
    } finally {
      setApplying(false);
    }
  };

  const handleHarvestRuntimes = async () => {
    setRtBusy(true);
    try {
      const count = await api.syncRuntimesFromLibrary();
      sounds.confirm();
      onToast(
        count > 0
          ? t(lang, "gfx.rtHarvested", { count })
          : t(lang, "gfx.rtHarvestNone")
      );
      loadRuntimes();
      onRefreshDlss5?.();
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setRtBusy(false);
    }
  };

  const handleImportDll = async () => {
    const file = await api.pickFile(t(lang, "gfx.rtPickDll"), ["dll"]);
    if (!file) return;
    setRtBusy(true);
    try {
      const info = await api.importRuntimeDll(file);
      sounds.confirm();
      onToast(
        t(lang, info.modified ? "gfx.rtImportedModified" : "gfx.rtImported", {
          name: info.name,
          ver: info.version || "OK",
        })
      );
      loadRuntimes();
      onRefreshDlss5?.();
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setRtBusy(false);
    }
  };

  const handleGiveBack = async (name: string) => {
    setRtBusy(true);
    try {
      const games = await api.giveBackOriginalRuntime(name);
      sounds.back();
      onToast(t(lang, "gfx.rtGivenBack", { name, games }));
      loadRuntimes();
      onRefreshDlss5?.();
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setRtBusy(false);
    }
  };

  const handleDeployAllRuntimes = async () => {
    setRtBusy(true);
    try {
      const res = await api.deployRuntimesAll(true, true, true);
      if (res.errors.length > 0) {
        onToast(formatBackendError(lang, res.errors[0]));
      } else if (res.copied_files > 0) {
        sounds.confirm();
        onToast(
          t(lang, "gfx.rtDeployedAll", {
            games: res.deployed_games,
            files: res.copied_files,
          })
        );
      } else {
        onToast(t(lang, vaultHasAny ? "gfx.rtNothingToGive" : "gfx.rtVaultEmpty"));
      }
      loadRuntimes();
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setRtBusy(false);
    }
  };

  const handleDeployOneGame = async (gameId: string) => {
    setRtBusy(true);
    try {
      const count = await api.deployRuntimesToGame(gameId, true, true, true);
      if (count > 0) {
        sounds.confirm();
        onToast(t(lang, "gfx.rtDeployedOne", { files: count }));
        loadRuntimes();
      } else {
        onToast(t(lang, vaultHasAny ? "gfx.rtNothingToGive" : "gfx.rtVaultEmpty"));
      }
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setRtBusy(false);
    }
  };

  const runtimeByGameId = useMemo(() => {
    const map = new Map<string, RuntimeOverview["games"][number]>();
    if (runtimes) {
      for (const g of runtimes.games) map.set(g.game_id, g);
    }
    return map;
  }, [runtimes]);

  const vaultHasAny = Boolean(
    runtimes &&
      (runtimes.vault.dlss.present ||
        runtimes.vault.dlss_fg.present ||
        runtimes.vault.fsr4_upscaler.present)
  );

  const groups = SETTING_GROUPS;

  return (
    <div
      className={
        embedded
          ? "space-y-5"
          : "flex-1 overflow-y-auto mango-scroll px-8 py-6 space-y-6 relative z-10"
      }
    >
      {/* Header strip */}
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="flex items-center gap-3">
            <h1
              className={
                embedded
                  ? "text-base font-extrabold tracking-tight"
                  : "text-2xl font-extrabold tracking-tight"
              }
            >
              {t(lang, "gfx.title")}
            </h1>
            <span
              className="px-3 py-0.5 rounded-full text-xs font-bold"
              style={
                activeCount > 0
                  ? {
                      background: "rgba(255, 107, 74, 0.16)",
                      color: "var(--accent-text)",
                      border: "1px solid rgba(255, 107, 74, 0.35)",
                    }
                  : {
                      background: "var(--bg-surface)",
                      color: "var(--text-secondary)",
                      border: "1px solid var(--border-subtle)",
                    }
              }
            >
              {activeCount > 0
                ? t(lang, "gfx.activeCount", { count: activeCount })
                : t(lang, "gfx.allDefault")}
            </span>
          </div>
          <p
            className="text-sm mt-0.5 max-w-2xl"
            style={{ color: "var(--text-secondary)" }}
          >
            {t(lang, "gfx.subtitle")}
          </p>
        </div>

        <div className="flex items-center gap-2.5">
          <button
            onClick={handleReset}
            disabled={activeCount === 0}
            className="px-4 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-40"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-strong)",
              color: "var(--text-primary)",
            }}
          >
            <RotateCcw className="w-3.5 h-3.5" />
            <span>{t(lang, "gfx.resetAll")}</span>
          </button>

          <button
            onClick={handleApply}
            disabled={applying || activeCount === 0}
            className="px-5 py-2 rounded-2xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 shadow-md disabled:opacity-40"
            style={{
              background:
                "var(--accent-gradient)",
            }}
          >
            {applying ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Check className="w-3.5 h-3.5" />
            )}
            <span>
              {applying ? t(lang, "gfx.applying") : t(lang, "gfx.applyNow")}
            </span>
          </button>
        </div>
      </div>

      {/* 1-Click Presets Strip */}
      <section
        className="rounded-3xl p-4 flex flex-wrap items-center justify-between gap-3"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div className="flex items-center gap-2">
          <Zap className="w-4 h-4 text-[var(--warning)]" />
          <span className="text-xs font-extrabold uppercase tracking-wider">
            {t(lang, "gfx.presetsTitle")}
          </span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {GRAPHICS_PRESETS.map((p) => (
            <button
              key={p.id}
              onClick={() => handleApplyPreset(p)}
              className="px-3.5 py-1.5 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110"
              style={{
                background: "var(--bg-canvas)",
                border: `1px solid ${p.accent}55`,
                color: "var(--text-primary)",
              }}
            >
              <span
                className="w-2 h-2 rounded-full"
                style={{ background: p.accent }}
              />
              <span>{t(lang, p.labelKey)}</span>
            </button>
          ))}
          {customPresets.map((cp) => (
            <div
              key={cp.id}
              data-custom-preset={cp.id}
              className="inline-flex items-center rounded-full overflow-hidden"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid rgba(255, 107, 74, 0.45)",
              }}
            >
              <button
                type="button"
                onClick={() => {
                  sounds.confirm();
                  onChangeGraphics({ ...DEFAULT_GLOBAL_GRAPHICS, ...cp.graphics });
                  onToast(t(lang, "gfx.presetApplied", { name: cp.name }));
                }}
                className="pl-3 pr-2 py-1.5 text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
                style={{ color: "var(--text-primary)" }}
              >
                <span className="w-2 h-2 rounded-full bg-[#FF6B4A]" />
                <span>{cp.name}</span>
              </button>
              {onSaveCustomPresets && (
                <button
                  type="button"
                  onClick={() => {
                    sounds.back();
                    onSaveCustomPresets(customPresets.filter((item) => item.id !== cp.id));
                  }}
                  title={t(lang, "gfx.presetDelete")}
                  aria-label={t(lang, "gfx.presetDelete")}
                  className="pr-2.5 pl-1 py-1.5 cursor-pointer opacity-60 hover:opacity-100"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <X className="w-3 h-3" />
                </button>
              )}
            </div>
          ))}
          {onSaveCustomPresets &&
            (savingPreset ? (
              <form onSubmit={handleSaveCustomPreset} className="flex items-center gap-1.5">
                <input
                  type="text"
                  autoFocus
                  maxLength={36}
                  value={presetName}
                  onChange={(e) => setPresetName(e.target.value)}
                  placeholder={t(lang, "gfx.presetPlaceholder")}
                  className="px-3 py-1 rounded-full text-xs font-semibold outline-none w-44"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-strong)",
                    color: "var(--text-primary)",
                  }}
                />
                <button
                  type="submit"
                  disabled={!presetName.trim()}
                  className="px-3 py-1 rounded-full text-xs font-bold text-white cursor-pointer disabled:opacity-40"
                  style={{ background: "var(--accent-gradient)" }}
                >
                  {t(lang, "set.save")}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setSavingPreset(false);
                    setPresetName("");
                  }}
                  aria-label={t(lang, "set.cancel")}
                  className="p-1 rounded-full cursor-pointer hover:bg-[var(--hover-bg)]"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </form>
            ) : (
              <button
                type="button"
                data-save-custom-preset="true"
                onClick={() => {
                  sounds.tick();
                  setSavingPreset(true);
                }}
                className="px-3 py-1.5 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px dashed var(--border-strong)",
                  color: "var(--text-secondary)",
                }}
              >
                <BookmarkPlus className="w-3.5 h-3.5 text-[var(--accent-text)]" />
                <span>{t(lang, "gfx.savePreset")}</span>
              </button>
            ))}
        </div>
      </section>

      {/* DLSS & FSR 4 Shared Runtime Vault Card */}
      {runtimes && (
        <RuntimeVaultCard
          lang={lang}
          runtimes={runtimes}
          busy={rtBusy}
          vaultHasAny={vaultHasAny}
          onHarvest={handleHarvestRuntimes}
          onImport={handleImportDll}
          onDeployAll={handleDeployAllRuntimes}
          onGiveBack={(name) => void handleGiveBack(name)}
        />
      )}

      {/* Community DLSS 5 Vault Card for Vulkan Emulators (Windows only) */}
      {!LINUX && dlss5Status?.supported && onImportDlss5File && onImportDlss5Folder && onClearDlss5 && (
        <Dlss5VaultCard
          lang={lang}
          status={dlss5Status}
          busyAction={dlss5BusyAction}
          onImportFile={onImportDlss5File}
          onImportFolder={onImportDlss5Folder}
          onImportPaths={onImportDlss5Paths}
          onClear={onClearDlss5}
          onStatus={onDlss5Status}
          emulatorSettings={emulatorSettings}
          emulatedConsoles={emulatedConsoles}
          onSaveEmulatorSettings={onSaveEmulatorSettings}
          onRefresh={onRefreshDlss5}
          notes={dlss5Notes}
          onToast={onToast}
        />
      )}

      {/* Main 2-column grid */}
      <div className="grid grid-cols-1 xl:grid-cols-12 gap-6 pb-8 items-start">
        {/* Left: Global Graphics Option Cards */}
        <div className="xl:col-span-8 space-y-5">
          {groups.map((grp) => {
            const Icon = grp.icon;
            return (
              <section
                key={grp.id}
                className="rounded-3xl p-5 space-y-4"
                style={{
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <div className="flex items-center gap-2.5">
                  <div
                    className="w-8 h-8 rounded-2xl flex items-center justify-center"
                    style={{
                      background: `${grp.accent}22`,
                      color: grp.accent,
                    }}
                  >
                    <Icon className="w-4 h-4" />
                  </div>
                  <h2 className="text-sm font-extrabold uppercase tracking-wider">
                    {t(lang, grp.titleKey)}
                  </h2>
                </div>

                <div className="space-y-3">
                  {grp.rows.map((row) => {
                    const current = graphics[row.field] || "game";
                    const isOverridden = current !== "game";
                    return (
                      <div
                        key={row.field}
                        className="rounded-2xl p-3.5 space-y-2.5 transition-colors"
                        style={{
                          background: "var(--bg-canvas)",
                          border: isOverridden
                            ? "1px solid rgba(255, 107, 74, 0.45)"
                            : "1px solid var(--border-subtle)",
                        }}
                      >
                        <div className="flex items-start justify-between gap-2">
                          <div>
                            <div className="flex items-center gap-2">
                              <span className="text-sm font-bold">
                                {t(lang, row.labelKey)}
                              </span>
                              {isOverridden && (
                                <span className="px-2 py-0.2 rounded-full text-[10px] font-extrabold uppercase tracking-wider bg-[#FF6B4A]/20 text-[var(--accent-text)]">
                                  {t(lang, "gfx.overrideBadge")}
                                </span>
                              )}
                            </div>
                            <div
                              className="text-[11px] leading-snug mt-0.5"
                              style={{ color: "var(--text-muted)" }}
                            >
                              {t(lang, row.helpKey)}
                            </div>
                          </div>
                        </div>

                        <div className="flex flex-wrap gap-1.5">
                          {row.choices.map((ch) => {
                            const selected = current === ch.value;
                            const isGameDefault = ch.value === "game";
                            const label = ch.labelKey
                              ? t(lang, ch.labelKey)
                              : ch.rawLabel || ch.value;
                            return (
                              <button
                                key={ch.value}
                                onClick={() => setField(row.field, ch.value)}
                                className="px-3 py-1.5 rounded-full text-xs font-semibold transition-all cursor-pointer hover:brightness-110"
                                style={
                                  selected
                                    ? isGameDefault
                                      ? {
                                          background: "var(--text-primary)",
                                          color: "var(--bg-canvas)",
                                        }
                                      : {
                                          background:
                                            "var(--accent-gradient)",
                                          color: "#fff",
                                        }
                                    : {
                                        background: "var(--bg-surface)",
                                        color: "var(--text-secondary)",
                                        border:
                                          "1px solid var(--border-subtle)",
                                      }
                                }
                              >
                                {label}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </section>
            );
          })}
        </div>

        {/* Right: Live Per-Game Compatibility & Runtime Status Panel */}
        <GameCompatibilityPanel
          lang={lang}
          previews={previews}
          busy={rtBusy}
          runtimeByGameId={runtimeByGameId}
          vaultHasAny={vaultHasAny}
          onToggleGameGlobal={onToggleGameGlobal}
          onDeployOne={handleDeployOneGame}
        />
      </div>
    </div>
  );
};
