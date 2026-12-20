// The shape of an emulator's setting, and the choices several emulators share.

import { t, type Lang, type TranslationKey } from "../i18n";

export interface EmuOptionChoice {
  value: string;
  labelKey?: TranslationKey;
  raw?: string;
}

export interface EmuSettingField {
  key: string;
  labelKey: TranslationKey;
  helpKey?: TranslationKey;
  kind: "pills" | "select" | "toggle" | "range";
  options?: EmuOptionChoice[];
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  /** What the first notch of a slider stands for, when it is 0, and what its last one does. */
  zeroLabelKey?: TranslationKey;
  maxLabelKey?: TranslationKey;
  perGame?: boolean;
  visibleWhen?: (values: Record<string, unknown>) => boolean;
}

export interface EmuSettingGroup {
  id: string;
  titleKey: TranslationKey;
  fields: EmuSettingField[];
}

/** What a slider says of its value. */
export function rangeLabel(field: EmuSettingField, value: number, lang: Lang): string {
  if (value === 0 && field.zeroLabelKey) return t(lang, field.zeroLabelKey);
  if (field.max !== undefined && value >= field.max && field.maxLabelKey) return t(lang, field.maxLabelKey);
  return `${value}${field.unit ?? ""}`;
}

export const GLOBAL_ON_OFF: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "on", labelKey: "gfx.on" },
  { value: "off", labelKey: "gfx.off" },
];

export const SWITCH_RESOLUTIONS: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "0.5x", raw: "0.5× (360p/540p)" },
  { value: "0.75x", raw: "0.75× (540p/810p)" },
  { value: "1x", raw: "1× (720p/1080p)" },
  { value: "1.25x", raw: "1.25×" },
  { value: "1.5x", raw: "1.5× (1080p/1620p)" },
  { value: "2x", raw: "2× (1440p/2160p)" },
  { value: "3x", raw: "3× (2160p/3240p)" },
  { value: "4x", raw: "4× (2880p/4320p)" },
];

export const SWITCH_ASPECT: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "16:9", raw: "16:9" },
  { value: "16:10", raw: "16:10" },
  { value: "21:9", raw: "21:9" },
  { value: "4:3", raw: "4:3" },
  { value: "stretch", labelKey: "emu.optStretch" },
];

export const SWITCH_VSYNC: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "off", labelKey: "gfx.off" },
  { value: "mailbox", raw: "Mailbox" },
  { value: "fifo", raw: "FIFO" },
  { value: "fifo_relaxed", raw: "FIFO Relaxed" },
];

export const SWITCH_ANISO: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "auto", labelKey: "gfx.auto" },
  { value: "default", labelKey: "emu.optDefault" },
  { value: "2x", raw: "2×" },
  { value: "4x", raw: "4×" },
  { value: "8x", raw: "8×" },
  { value: "16x", raw: "16×" },
];

export const SWITCH_LANGUAGES: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "fr", raw: "Français" },
  { value: "en-US", raw: "English (US)" },
  { value: "en-GB", raw: "English (UK)" },
  { value: "de", raw: "Deutsch" },
  { value: "es", raw: "Español" },
  { value: "it", raw: "Italiano" },
  { value: "ja", raw: "日本語" },
  { value: "ko", raw: "한국어" },
  { value: "zh", raw: "中文" },
];

export const SWITCH_REGIONS: EmuOptionChoice[] = [
  { value: "europe", raw: "Europe" },
  { value: "usa", raw: "USA" },
  { value: "japan", raw: "Japan" },
  { value: "australia", raw: "Australia" },
];

export const SWITCH_AUDIO_MODES: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "mono", raw: "Mono" },
  { value: "stereo", labelKey: "emu.optStereo" },
  { value: "surround", raw: "Surround" },
];

export const SWITCH_MEMORY: EmuOptionChoice[] = [
  { value: "4gb", raw: "4 GB" },
  { value: "6gb", raw: "6 GB" },
  { value: "8gb", raw: "8 GB" },
  { value: "10gb", raw: "10 GB" },
  { value: "12gb", raw: "12 GB" },
];

export const SWITCH_FRAME_PACING: EmuOptionChoice[] = [
  { value: "auto", labelKey: "gfx.auto" },
  { value: "30", raw: "30 FPS" },
  { value: "60", raw: "60 FPS" },
  { value: "90", raw: "90 FPS" },
  { value: "120", raw: "120 FPS" },
];

export const SWITCH_DYNA: EmuOptionChoice[] = [
  { value: "disabled", labelKey: "gfx.off" },
  { value: "eds1", raw: "EDS1" },
  { value: "eds2", raw: "EDS2" },
  { value: "eds3", raw: "EDS3" },
];
