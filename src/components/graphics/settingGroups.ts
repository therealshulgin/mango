import React from "react";
import { Gauge, Globe, Monitor, Sparkles } from "lucide-react";
import { type TranslationKey } from "../../lib/i18n";

import type { GlobalGraphicsConfig } from "../../types/mango";

export interface OptionChoice {
  value: string;
  labelKey?: TranslationKey;
  rawLabel?: string;
}

export interface SettingRowSpec {
  field: keyof GlobalGraphicsConfig;
  labelKey: TranslationKey;
  helpKey: TranslationKey;
  choices: OptionChoice[];
}

/** The option cards of the graphics view: one per group, one row per setting. */
export const SETTING_GROUPS: {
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
