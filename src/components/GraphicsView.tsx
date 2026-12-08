import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Cpu,
  Download,
  Gauge,
  Globe,
  HardDriveDownload,
  Loader2,
  Monitor,
  Package,
  RotateCcw,
  SlidersHorizontal,
  Sparkles,
  Upload,
  Zap,
} from "lucide-react";
import { api } from "../lib/api";
import { formatBackendError, t, type Lang, type TranslationKey } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type {
  GameGraphicsPreview,
  GlobalGraphicsConfig,
  RuntimeOverview,
} from "../types/mango";

export const DEFAULT_GLOBAL_GRAPHICS: GlobalGraphicsConfig = {
  display_mode: "game",
  resolution: "game",
  aspect_ratio: "game",
  fps_limit: "game",
  vsync: "game",
  upscaler: "game",
  upscaler_quality: "game",
  dlss_preset: "game",
  frame_gen: "game",
  hdr: "game",
  low_latency: "game",
  perf_overlay: "game",
  aniso: "game",
  game_language: "game",
  button_prompts: "game",
  audio_channels: "game",
};

interface GraphicsPreset {
  id: string;
  labelKey: TranslationKey;
  accent: string;
  patch: Partial<GlobalGraphicsConfig>;
}

const GRAPHICS_PRESETS: GraphicsPreset[] = [
  {
    id: "game",
    labelKey: "gfx.presetGame",
    accent: "#94A3B8",
    patch: {},
  },
  {
    id: "4k_dlss",
    labelKey: "gfx.preset4k",
    accent: "#FF6B4A",
    patch: {
      display_mode: "borderless",
      resolution: "2160p",
      fps_limit: "60",
      vsync: "fast",
      upscaler: "dlss",
      upscaler_quality: "quality",
      dlss_preset: "k",
      low_latency: "on",
      aniso: "16",
    },
  },
  {
    id: "1440_120",
    labelKey: "gfx.preset1440",
    accent: "#38BDF8",
    patch: {
      display_mode: "borderless",
      resolution: "1440p",
      fps_limit: "120",
      vsync: "fast",
      upscaler: "dlss",
      upscaler_quality: "balanced",
      dlss_preset: "k",
      frame_gen: "2x",
      low_latency: "on",
      aniso: "16",
    },
  },
  {
    id: "handheld_40",
    labelKey: "gfx.presetHandheld",
    accent: "#2DD4BF",
    patch: {
      display_mode: "fullscreen",
      resolution: "720p",
      aspect_ratio: "16:10",
      fps_limit: "40",
      vsync: "on",
      upscaler: "fsr3",
      upscaler_quality: "quality",
    },
  },
];

export function countActiveGraphicsOverrides(
  gfx: GlobalGraphicsConfig | undefined
): number {
  if (!gfx) return 0;
  return Object.values(gfx).filter((v) => v && v !== "game").length;
}

interface OptionChoice {
  value: string;
  labelKey?: TranslationKey;
  rawLabel?: string;
}

interface SettingRowSpec {
  field: keyof GlobalGraphicsConfig;
  labelKey: TranslationKey;
  helpKey: TranslationKey;
  choices: OptionChoice[];
}

interface GraphicsViewProps {
  lang: Lang;
  graphics: GlobalGraphicsConfig;
  onChangeGraphics: (next: GlobalGraphicsConfig) => void;
  onApplyAll: (cfg: GlobalGraphicsConfig) => Promise<void>;
  onToggleGameGlobal: (gameId: string, enabled: boolean) => Promise<void>;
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
  onToast,
  libraryVersion,
  embedded = false,
}) => {
  const [previews, setPreviews] = useState<GameGraphicsPreview[]>([]);
  const [runtimes, setRuntimes] = useState<RuntimeOverview | null>(null);
  const [applying, setApplying] = useState(false);
  const [rtBusy, setRtBusy] = useState(false);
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

  // DLL runtime inspection only when the library changes (not on every option click)
  useEffect(() => {
    loadRuntimes();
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
        t(lang, "gfx.rtImported", {
          name: info.name,
          ver: info.version || "OK",
        })
      );
      loadRuntimes();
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
        onToast(t(lang, "gfx.rtVaultEmpty"));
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
        onToast(t(lang, "gfx.rtVaultEmpty"));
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

  const groups: {
    id: string;
    titleKey: TranslationKey;
    icon: React.FC<{ className?: string }>;
    accent: string;
    rows: SettingRowSpec[];
  }[] = [
    {
      id: "display",
      titleKey: "gfx.groupDisplay",
      icon: Monitor,
      accent: "#38BDF8",
      rows: [
        {
          field: "display_mode",
          labelKey: "gfx.displayMode",
          helpKey: "gfx.displayModeHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "windowed", labelKey: "gfx.windowed" },
            { value: "borderless", labelKey: "gfx.borderless" },
            { value: "fullscreen", labelKey: "gfx.fullscreen" },
          ],
        },
        {
          field: "resolution",
          labelKey: "gfx.resolution",
          helpKey: "gfx.resolutionHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "720p", rawLabel: "720p" },
            { value: "1080p", rawLabel: "1080p" },
            { value: "1440p", rawLabel: "1440p" },
            { value: "2160p", rawLabel: "4K (2160p)" },
            { value: "3440x1440", rawLabel: "3440×1440" },
            { value: "5120x1440", rawLabel: "5120×1440" },
          ],
        },
        {
          field: "aspect_ratio",
          labelKey: "gfx.aspectRatio",
          helpKey: "gfx.aspectRatioHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "16:9", rawLabel: "16:9" },
            { value: "16:10", rawLabel: "16:10" },
            { value: "21:9", rawLabel: "21:9" },
            { value: "32:9", rawLabel: "32:9" },
            { value: "auto", labelKey: "gfx.auto" },
          ],
        },
        {
          field: "hdr",
          labelKey: "gfx.hdr",
          helpKey: "gfx.hdrHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "off", labelKey: "gfx.off" },
            { value: "on", labelKey: "gfx.on" },
          ],
        },
      ],
    },
    {
      id: "upscaling",
      titleKey: "gfx.groupUpscaling",
      icon: Sparkles,
      accent: "#FF6B4A",
      rows: [
        {
          field: "upscaler",
          labelKey: "gfx.upscaler",
          helpKey: "gfx.upscalerHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "off", labelKey: "gfx.off" },
            { value: "dlss", rawLabel: "NVIDIA DLSS" },
            { value: "fsr3", rawLabel: "AMD FSR 3.1" },
            { value: "fsr4", rawLabel: "AMD FSR 4" },
          ],
        },
        {
          field: "upscaler_quality",
          labelKey: "gfx.upscalerQuality",
          helpKey: "gfx.upscalerQualityHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "native", labelKey: "gfx.nativeDlaa" },
            { value: "quality", labelKey: "gfx.quality" },
            { value: "balanced", labelKey: "gfx.balanced" },
            { value: "performance", labelKey: "gfx.performance" },
            { value: "ultra_performance", labelKey: "gfx.ultraPerf" },
          ],
        },
        {
          field: "dlss_preset",
          labelKey: "gfx.dlssPreset",
          helpKey: "gfx.dlssPresetHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "default", labelKey: "gfx.dlssPresetDefault" },
            { value: "k", rawLabel: "DLSS 4 (K)" },
            { value: "j", rawLabel: "DLSS 4 (J)" },
            { value: "m", rawLabel: "DLSS 4.5 (M)" },
            { value: "l", rawLabel: "DLSS 4.5 (L)" },
            { value: "e", rawLabel: "DLSS 3 CNN (E)" },
          ],
        },
        {
          field: "frame_gen",
          labelKey: "gfx.frameGen",
          helpKey: "gfx.frameGenHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "off", labelKey: "gfx.off" },
            { value: "auto", labelKey: "gfx.auto" },
            { value: "2x", rawLabel: "2x" },
            { value: "3x", rawLabel: "3x" },
            { value: "4x", rawLabel: "4x" },
          ],
        },
        {
          field: "fps_limit",
          labelKey: "gfx.fpsLimit",
          helpKey: "gfx.fpsLimitHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "30", rawLabel: "30" },
            { value: "40", rawLabel: "40" },
            { value: "60", rawLabel: "60" },
            { value: "90", rawLabel: "90" },
            { value: "120", rawLabel: "120" },
            { value: "144", rawLabel: "144" },
            { value: "display", labelKey: "gfx.displayRefresh" },
            { value: "unlimited", labelKey: "gfx.unlimited" },
          ],
        },
      ],
    },
    {
      id: "quality",
      titleKey: "gfx.groupQuality",
      icon: Gauge,
      accent: "#2DD4BF",
      rows: [
        {
          field: "vsync",
          labelKey: "gfx.vsync",
          helpKey: "gfx.vsyncHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "off", labelKey: "gfx.off" },
            { value: "fast", labelKey: "gfx.fastMailbox" },
            { value: "on", labelKey: "gfx.onFifo" },
          ],
        },
        {
          field: "low_latency",
          labelKey: "gfx.lowLatency",
          helpKey: "gfx.lowLatencyHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "off", labelKey: "gfx.off" },
            { value: "on", labelKey: "gfx.on" },
            { value: "boost", rawLabel: "Boost" },
          ],
        },
        {
          field: "perf_overlay",
          labelKey: "gfx.perfOverlay",
          helpKey: "gfx.perfOverlayHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "off", labelKey: "gfx.off" },
            { value: "fps", rawLabel: "FPS" },
            { value: "full", labelKey: "gfx.fullOverlay" },
          ],
        },
        {
          field: "aniso",
          labelKey: "gfx.aniso",
          helpKey: "gfx.anisoHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "4", rawLabel: "4x" },
            { value: "8", rawLabel: "8x" },
            { value: "16", rawLabel: "16x" },
          ],
        },
      ],
    },
    {
      id: "game_audio",
      titleKey: "gfx.groupGame",
      icon: Globe,
      accent: "#A78BFA",
      rows: [
        {
          field: "game_language",
          labelKey: "gfx.gameLanguage",
          helpKey: "gfx.gameLanguageHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "fr", rawLabel: "Français" },
            { value: "en-US", rawLabel: "English (US)" },
            { value: "en-GB", rawLabel: "English (UK)" },
            { value: "de", rawLabel: "Deutsch" },
            { value: "es", rawLabel: "Español" },
            { value: "it", rawLabel: "Italiano" },
            { value: "ja", rawLabel: "日本語" },
          ],
        },
        {
          field: "button_prompts",
          labelKey: "gfx.buttonPrompts",
          helpKey: "gfx.buttonPromptsHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "nintendo", labelKey: "gfx.promptsNintendo" },
            { value: "xbox", labelKey: "gfx.promptsXbox" },
            { value: "playstation", labelKey: "gfx.promptsPs" },
            { value: "pc", labelKey: "gfx.promptsPc" },
          ],
        },
        {
          field: "audio_channels",
          labelKey: "gfx.audioChannels",
          helpKey: "gfx.audioChannelsHelp",
          choices: [
            { value: "game", labelKey: "gfx.gameChoice" },
            { value: "auto", labelKey: "gfx.auto" },
            { value: "stereo", labelKey: "gfx.audioStereo" },
            { value: "5.1", labelKey: "gfx.audioSurround" },
          ],
        },
      ],
    },
  ];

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
        <div className="flex flex-wrap gap-2">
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
        </div>
      </section>

      {/* DLSS & FSR 4 Shared Runtime Vault Card */}
      {runtimes && (
        <section
          className="rounded-3xl p-5 flex flex-wrap items-center justify-between gap-4"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <div className="space-y-2 min-w-[260px] flex-1">
            <div className="flex items-center gap-2.5">
              <div
                className="w-8 h-8 rounded-2xl flex items-center justify-center"
                style={{
                  background: "rgba(34, 197, 94, 0.16)",
                  color: "var(--success)",
                }}
              >
                <Package className="w-4 h-4" />
              </div>
              <div>
                <h2 className="text-sm font-extrabold">
                  {t(lang, "gfx.rtTitle")}
                </h2>
                <p
                  className="text-[11px]"
                  style={{ color: "var(--text-muted)" }}
                >
                  {t(lang, "gfx.rtDesc")}
                </p>
              </div>
            </div>

            <div className="flex flex-wrap gap-2 pt-0.5">
              {[
                { label: "NVIDIA DLSS", info: runtimes.vault.dlss },
                { label: "DLSS Frame Gen", info: runtimes.vault.dlss_fg },
                { label: "AMD FSR 4", info: runtimes.vault.fsr4_upscaler },
              ].map((item) => (
                <span
                  key={item.label}
                  className="px-2.5 py-1 rounded-full text-[11px] font-mono font-semibold"
                  style={
                    item.info.present
                      ? {
                          background: "rgba(34, 197, 94, 0.14)",
                          color: "var(--success)",
                          border: "1px solid rgba(34, 197, 94, 0.3)",
                        }
                      : {
                          background: "var(--bg-canvas)",
                          color: "var(--text-muted)",
                          border: "1px solid var(--border-subtle)",
                        }
                  }
                >
                  {item.label}:{" "}
                  {item.info.present
                    ? item.info.version || t(lang, "gfx.rtPresent")
                    : t(lang, "gfx.rtMissing")}
                </span>
              ))}
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              onClick={handleHarvestRuntimes}
              disabled={rtBusy}
              className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-strong)",
                color: "var(--text-primary)",
              }}
            >
              {rtBusy ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <HardDriveDownload className="w-3.5 h-3.5 text-[var(--info)]" />
              )}
              <span>{t(lang, "gfx.rtHarvest")}</span>
            </button>

            <button
              onClick={handleImportDll}
              disabled={rtBusy}
              className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-strong)",
                color: "var(--text-primary)",
              }}
            >
              <Upload className="w-3.5 h-3.5 text-[var(--warning)]" />
              <span>{t(lang, "gfx.rtImport")}</span>
            </button>

            <button
              onClick={handleDeployAllRuntimes}
              disabled={rtBusy || !vaultHasAny}
              className="px-4 py-2 rounded-2xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
              style={{
                background: "var(--info-gradient)",
              }}
            >
              <Download className="w-3.5 h-3.5" />
              <span>{t(lang, "gfx.rtDeployAll")}</span>
            </button>
          </div>
        </section>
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
        <aside
          className="xl:col-span-4 rounded-3xl p-5 space-y-4 xl:sticky xl:top-6"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex items-center gap-2.5">
            <div
              className="w-8 h-8 rounded-2xl flex items-center justify-center"
              style={{
                background: "rgba(167, 139, 250, 0.16)",
                color: "var(--violet)",
              }}
            >
              <Cpu className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-sm font-extrabold">
                {t(lang, "gfx.gamesPanelTitle")}
              </h2>
              <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                {t(lang, "gfx.gamesPanelDesc")}
              </p>
            </div>
          </div>

          <div
            className="rounded-2xl px-3.5 py-2.5 text-[11px] leading-relaxed flex items-start gap-2"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            <SlidersHorizontal className="w-3.5 h-3.5 mt-0.5 text-[var(--accent-text)] shrink-0" />
            <span>{t(lang, "gfx.autoLaunchNote")}</span>
          </div>

          <div className="space-y-2.5">
            {previews.map((p) => {
              const rt = runtimeByGameId.get(p.game_id);
              return (
                <div
                  key={p.game_id}
                  className="rounded-2xl p-3.5 space-y-2"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="text-xs font-bold truncate">
                        {p.game_name}
                      </div>
                      <div
                        className="text-[10px] font-semibold uppercase tracking-wider"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {p.platform}
                      </div>
                    </div>

                    {p.has_ini && (
                      <button
                        onClick={() => {
                          sounds.tick();
                          onToggleGameGlobal(p.game_id, !p.use_global_graphics);
                        }}
                        className="px-2.5 py-1 rounded-full text-[10px] font-extrabold uppercase tracking-wider cursor-pointer transition-all shrink-0"
                        style={
                          p.use_global_graphics
                            ? {
                                background: "rgba(34, 197, 94, 0.16)",
                                color: "var(--success)",
                                border: "1px solid rgba(34, 197, 94, 0.35)",
                              }
                            : {
                                background: "var(--bg-surface)",
                                color: "var(--text-muted)",
                                border: "1px solid var(--border-strong)",
                              }
                        }
                      >
                        {p.use_global_graphics
                          ? t(lang, "gfx.globalOn")
                          : t(lang, "gfx.globalOff")}
                      </button>
                    )}
                  </div>

                  {/* Per-game DLSS / FSR DLL chips */}
                  {rt && (rt.supports_dlss || rt.supports_fsr4) && (
                    <div className="flex flex-wrap items-center gap-1">
                      {rt.supports_dlss && (
                        <span
                          className="px-2 py-0.5 rounded-md text-[10px] font-mono font-semibold"
                          style={
                            rt.dlss.present
                              ? {
                                  background: "rgba(34,197,94,0.12)",
                                  color: "var(--success)",
                                }
                              : {
                                  background: "rgba(245,158,11,0.12)",
                                  color: "var(--warning)",
                                }
                          }
                        >
                          DLSS{" "}
                          {rt.dlss.present
                            ? rt.dlss.version
                              ? `v${rt.dlss.version.split(".").slice(0, 3).join(".")}`
                              : "OK"
                            : "—"}
                        </span>
                      )}
                      {rt.supports_dlss_fg && (
                        <span
                          className="px-2 py-0.5 rounded-md text-[10px] font-mono font-semibold"
                          style={
                            rt.dlss_fg.present
                              ? {
                                  background: "rgba(34,197,94,0.12)",
                                  color: "var(--success)",
                                }
                              : {
                                  background: "var(--bg-surface)",
                                  color: "var(--text-muted)",
                                }
                          }
                        >
                          FG {rt.dlss_fg.present ? "OK" : "—"}
                        </span>
                      )}
                      {rt.supports_fsr4 && (
                        <span
                          className="px-2 py-0.5 rounded-md text-[10px] font-mono font-semibold"
                          style={
                            rt.fsr4.present
                              ? {
                                  background: "rgba(34,197,94,0.12)",
                                  color: "var(--success)",
                                }
                              : {
                                  background: "var(--bg-surface)",
                                  color: "var(--text-muted)",
                                }
                          }
                        >
                          FSR4 {rt.fsr4.present ? "OK" : "—"}
                        </span>
                      )}
                      {vaultHasAny && rt.target_dir_exists && (
                        <button
                          onClick={() => handleDeployOneGame(p.game_id)}
                          disabled={rtBusy}
                          title={t(lang, "gfx.rtDeployOne")}
                          className="ml-auto p-1 rounded-md hover:bg-[var(--hover-bg)] cursor-pointer text-[var(--info)]"
                        >
                          <Download className="w-3 h-3" />
                        </button>
                      )}
                    </div>
                  )}

                  {!p.has_ini ? (
                    <div
                      className="text-[11px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {t(lang, "gfx.noIni")}
                    </div>
                  ) : !p.ini_exists ? (
                    <div
                      className="text-[11px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {t(lang, "gfx.iniNotReady")}
                    </div>
                  ) : !p.use_global_graphics ? (
                    <div
                      className="text-[11px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {t(lang, "gfx.excluded")}
                    </div>
                  ) : p.overrides.length === 0 ? (
                    <div
                      className="text-[11px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {t(lang, "gfx.noActiveOverrides")}
                    </div>
                  ) : (
                    <div className="flex flex-wrap gap-1 pt-0.5">
                      {p.overrides.map(([k, v]) => (
                        <span
                          key={k}
                          className="px-2 py-0.5 rounded-lg text-[10px] font-mono font-semibold"
                          style={{
                            background: "rgba(255, 107, 74, 0.14)",
                            color: "var(--accent-text)",
                          }}
                        >
                          {k.includes("/") ? k.split("/")[1] : k}={v}
                        </span>
                      ))}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </aside>
      </div>
    </div>
  );
};
