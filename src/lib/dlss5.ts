import type { Platform } from "./platforms";
import { isVulkanBackendForPlatform } from "./emulators";
import { t, tCount, type Lang, type TranslationKey } from "./i18n";
import type { Dlss5AddonStatus, Dlss5Level, Dlss5Status, EmulatorSettingsConfig } from "../types/mango";

export type Dlss5EmulatorKey = "eden" | "lichii" | "dolphin" | "cemu" | "gopher64";

/** The emulators DLSS 5 runs in, each with the consoles it plays: a switch for those whose console is shown. */
export const DLSS5_EMULATORS: { key: Dlss5EmulatorKey; name: string; consoles: Platform[] }[] = [
  { key: "eden", name: "Eden", consoles: ["Switch"] },
  { key: "lichii", name: "Lichii", consoles: ["Switch 2"] },
  { key: "dolphin", name: "Dolphin", consoles: ["GameCube", "Wii"] },
  { key: "cemu", name: "Cemu", consoles: ["Wii U"] },
  { key: "gopher64", name: "gopher64", consoles: ["N64"] },
];

/** What the pack lacks, by the name the card gives it. */
const PARTS: Record<string, string | TranslationKey> = {
  reshade: "ReShade Add-on",
  reshade_old: "ReShade 6.8",
  dfc: "Deep Fried Chicken",
  dfc_partial: "dlss5.partDfcRest",
  feeder: "DLSS5-Feeder",
  feeder_off: "dlss5.partFeederOff",
  ngx_dlss: "dlss5.partDlss",
  ngx_dlssnr: "dlss5.partDlss5",
  ngx_dlssnr_modified: "dlss5.partDlss5Modified",
};

const part = (lang: Lang, missing: string): string => {
  const name = PARTS[missing] ?? missing;
  return name.startsWith("dlss5.") ? t(lang, name as TranslationKey) : name;
};

/** A version as the card says it: its first three numbers. */
export function shortVersion(version?: string | null): string | null {
  if (!version) return null;
  return version.split(".").slice(0, 3).join(".");
}

/** How many files, and which when they are few: the player knows what to look for. */
function filesLine(lang: Lang, key: "dlss5.filesAltered" | "dlss5.filesLacking", files: string[]): string | null {
  if (files.length === 0) return null;
  const names = files.length > 2 ? "" : ` : ${files.map((f) => f.split("/").pop()).join(", ")}`;
  return `${tCount(lang, key, files.length)}${names}`;
}

/** A graphics card as the card names it: "RTX 4090" for "NVIDIA GeForce RTX 4090". */
export function shortGpu(name: string): string {
  return name.replace(/^NVIDIA\s+/i, "").replace(/^GeForce\s+/i, "").trim();
}

/** What the card says of the pack: ready, what it lacks, or that it needs an NVIDIA RTX. */
export function dlss5StateLine(lang: Lang, status: Dlss5Status): string {
  if (status.ready) return t(lang, "dlss5.ready");
  const missing = status.missing_components;
  if (missing.includes("gpu")) return t(lang, "dlss5.needsRtx");
  const parts = missing.map((m) => part(lang, m));
  return parts.length > 0 ? t(lang, "dlss5.missing", { parts: parts.join(", ") }) : t(lang, "dlss5.notReady");
}

export interface Dlss5Line {
  key: "reshade" | "dfc" | "dlss5" | "dlss";
  label: string;
  value: string;
  ok: boolean;
  /** Said under the line: Deep Fried Chicken's files not as released, the DLL the card needs */
  note?: string;
}

/** The pack in four lines: ReShade, Deep Fried Chicken, the neural rendering DLL for the card, NVIDIA's upscaler. */
export function dlss5Lines(lang: Lang, status: Dlss5Status): Dlss5Line[] {
  const missing = status.missing_components;
  const absent = t(lang, "dlss5.absent");
  const there = t(lang, "gfx.rtPresent");

  const reshadeVersion = shortVersion(status.reshade.version);
  const reshadeOld = missing.includes("reshade_old");
  const reshade: Dlss5Line = {
    key: "reshade",
    label: "ReShade",
    value: !status.reshade.present
      ? absent
      : reshadeOld
        ? t(lang, "dlss5.tooOld", { version: reshadeVersion ?? there })
        : (reshadeVersion ?? there),
    ok: status.reshade.present && !reshadeOld,
  };

  const altered = status.dfc_altered ?? [];
  const lacking = status.dfc_missing ?? [];
  const total = status.dfc.file_count + lacking.length;
  const counted = status.dfc.file_count > 3 || lacking.length > 0;
  const dfcNotes = [
    filesLine(lang, "dlss5.filesAltered", altered),
    filesLine(lang, "dlss5.filesLacking", lacking),
  ].filter((n): n is string => n !== null);
  const partial = missing.includes("dfc_partial");
  const dfc: Dlss5Line = {
    key: "dfc",
    label: "Deep Fried Chicken",
    value: !status.dfc.present
      ? absent
      : `${shortVersion(status.dfc.version) ?? there}${counted ? ` (${status.dfc.file_count}/${total})` : ""}`,
    ok: status.dfc.present && !partial,
    note: dfcNotes.length > 0 ? dfcNotes.join(" - ") : undefined,
  };

  const nr = status.ngx_dlssnr;
  // NVIDIA's own runs on an RTX 50 alone: said of an older RTX, never of a card nobody named nor of no RTX at all
  const fits = (status.dlssnr_fits ?? true) || !status.gpu || nr.nvidia_signed === false;
  const maker = nr.nvidia_signed === false ? t(lang, "dlss5.modified") : "NVIDIA";
  const forCard = status.gpu ? `, ${t(lang, "dlss5.forCard", { gpu: shortGpu(status.gpu) })}` : "";
  const dlss5: Dlss5Line = {
    key: "dlss5",
    label: "DLSS 5",
    value: !nr.present
      ? absent
      : fits
        ? `${shortVersion(nr.version) ?? there}, ${maker}${forCard}`
        : `${shortVersion(nr.version) ?? there}, ${maker} : ${t(lang, "dlss5.rtx50Only")}`,
    ok: nr.present && fits,
    note: nr.present && !fits ? t(lang, "dlss5.needsModified") : undefined,
  };

  const dlss: Dlss5Line = {
    key: "dlss",
    label: "DLSS",
    value: status.ngx_dlss.present ? (shortVersion(status.ngx_dlss.version) ?? there) : absent,
    ok: status.ngx_dlss.present,
  };
  return [reshade, dfc, dlss5, dlss];
}

/** Whether DLSS 5 runs for an emulator: switched on, and its renderer on Vulkan. */
export function dlss5On(settings: EmulatorSettingsConfig, key: Dlss5EmulatorKey, console: Platform): boolean {
  const values = settings[key] as unknown as Record<string, unknown>;
  return Boolean(values.dlss5) && isVulkanBackendForPlatform(console, values);
}

/** The emulators' settings with DLSS 5 switched for one of them: switched on, its renderer goes to Vulkan, which it
 * needs. The same setting as the emulator's own page. */
export function withDlss5(
  settings: EmulatorSettingsConfig,
  key: Dlss5EmulatorKey,
  on: boolean
): { next: EmulatorSettingsConfig; toVulkan: boolean } {
  const values = settings[key] as unknown as Record<string, unknown>;
  const renderer = key === "cemu" ? "graphics_api" : key === "eden" || key === "dolphin" ? "backend" : null;
  const toVulkan = on && renderer !== null && (values[renderer] ?? "vulkan") !== "vulkan";
  const patched = { ...values, dlss5: on, ...(toVulkan && renderer ? { [renderer]: "vulkan" } : {}) };
  return { next: { ...settings, [key]: patched } as EmulatorSettingsConfig, toVulkan };
}

/** How strongly DLSS 5 changes the picture, from the mildest. */
export const DLSS5_LEVELS: { level: Dlss5Level; label: TranslationKey }[] = [
  { level: "light", label: "dlss5.light" },
  { level: "normal", label: "dlss5.normal" },
  { level: "strong", label: "dlss5.strong" },
];

/** What to know of the level chosen: the strong one costs a second pass, another one was set in game. */
export function dlss5LevelNote(lang: Lang, level: Dlss5Status["level"]): string | null {
  if (level === "strong") return t(lang, "dlss5.strongNote");
  return level === "custom" ? t(lang, "dlss5.customNote") : null;
}

/** What an add-on is, as the card says it. */
export function addonKind(lang: Lang, addon: Dlss5AddonStatus): string {
  if (addon.kind === "feeder") return t(lang, "dlss5.kindFeeder");
  if (addon.kind === "neural") return t(lang, "dlss5.kindNeural");
  return t(lang, "dlss5.kindOther");
}

/** Deep Fried Chicken 7 works alone: a feeder or a neural tool beside it is best left off. */
export function addonNote(lang: Lang, status: Dlss5Status, addon: Dlss5AddonStatus): string | null {
  const worksAlone = status.dfc.present && status.feeder_needed === false;
  return worksAlone && (addon.kind === "feeder" || addon.kind === "neural") ? t(lang, "dlss5.worksAlone") : null;
}
