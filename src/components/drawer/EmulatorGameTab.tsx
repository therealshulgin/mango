import React, { useMemo, useState } from "react";
import { Minus, Plus, RotateCcw, SlidersHorizontal } from "lucide-react";
import {
  EMULATOR_SCHEMA,
  PLATFORM_TO_EMULATOR_KEY,
  mergeEmulatorSettings,
  type EmuOptionChoice,
  type EmuSettingField,
} from "../../lib/emulators";
import { t, type Lang } from "../../lib/i18n";
import { EMULATION_ENGINES, type Platform } from "../../lib/platforms";
import { sounds } from "../../lib/sounds";
import type { EmulatorSettingsConfig, GameEntry } from "../../types/mango";

interface EmulatorGameTabProps {
  game: GameEntry;
  lang: Lang;
  emulatorSettings: EmulatorSettingsConfig;
  onToggleGlobalGraphics: (enabled: boolean) => void;
  onSaveOverrides: (overrides: Record<string, unknown> | null) => Promise<void>;
  onOpenEmulatorSettings: () => void;
  onClose: () => void;
}

function optionText(lang: Lang, opt: EmuOptionChoice): string {
  return opt.labelKey ? t(lang, opt.labelKey) : opt.raw ?? opt.value;
}

/** Per-game emulator settings shown inside the Game Detail Drawer for emulated titles. */
export const EmulatorGameTab: React.FC<EmulatorGameTabProps> = ({
  game,
  lang,
  emulatorSettings,
  onToggleGlobalGraphics,
  onSaveOverrides,
  onOpenEmulatorSettings,
  onClose,
}) => {
  const platform = game.platform as Platform;
  const emuKey = PLATFORM_TO_EMULATOR_KEY[platform];
  const engineName = EMULATION_ENGINES[platform] ?? game.platform;
  const [saving, setSaving] = useState(false);

  const normalized = useMemo(
    () => mergeEmulatorSettings(emulatorSettings),
    [emulatorSettings]
  );
  const baseValues = useMemo(
    () =>
      (emuKey ? normalized[emuKey] : {}) as unknown as Record<string, unknown>,
    [emuKey, normalized]
  );
  const overrides = useMemo<Record<string, unknown>>(
    () =>
      game.emulator_overrides && typeof game.emulator_overrides === "object"
        ? { ...game.emulator_overrides }
        : {},
    [game.emulator_overrides]
  );
  const effective = useMemo(
    () => ({ ...baseValues, ...overrides }),
    [baseValues, overrides]
  );
  const overrideCount = Object.keys(overrides).length;

  const perGameFields = useMemo(() => {
    const groups = EMULATOR_SCHEMA[platform] ?? [];
    const list: EmuSettingField[] = [];
    for (const group of groups) {
      for (const field of group.fields) {
        if (field.perGame) list.push(field);
      }
    }
    return list;
  }, [platform]);

  const setOverride = async (key: string, value: unknown) => {
    const next = { ...overrides };
    if (baseValues[key] === value) {
      delete next[key];
    } else {
      next[key] = value;
    }
    setSaving(true);
    try {
      await onSaveOverrides(Object.keys(next).length > 0 ? next : null);
    } finally {
      setSaving(false);
    }
  };

  const handleReset = async () => {
    sounds.back();
    setSaving(true);
    try {
      await onSaveOverrides(null);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* Global graphics toggle banner */}
      <div
        className="rounded-2xl p-3.5 space-y-2"
        style={{
          background: game.use_global_graphics
            ? "rgba(255, 107, 74, 0.08)"
            : "var(--bg-canvas)",
          border: game.use_global_graphics
            ? "1px solid rgba(255, 107, 74, 0.3)"
            : "1px solid var(--border-subtle)",
        }}
      >
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-bold flex items-center gap-1.5">
            <SlidersHorizontal className="w-3.5 h-3.5 text-[var(--accent-text)]" />
            {t(lang, "emu.gameProfileTitle", { engine: engineName })}
          </span>
          <button
            type="button"
            onClick={() => {
              sounds.tick();
              onToggleGlobalGraphics(!game.use_global_graphics);
            }}
            className="px-2.5 py-1 rounded-full text-[10px] font-extrabold uppercase tracking-wider cursor-pointer"
            style={
              game.use_global_graphics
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
            {game.use_global_graphics
              ? t(lang, "gfx.globalOn")
              : t(lang, "gfx.globalOff")}
          </button>
        </div>
        <p className="text-[11px] leading-snug" style={{ color: "var(--text-secondary)" }}>
          {t(lang, "emu.gameProfileDesc", { engine: engineName })}
        </p>
        <div className="flex items-center justify-between gap-2 pt-0.5">
          <button
            type="button"
            onClick={() => {
              sounds.tick();
              onClose();
              onOpenEmulatorSettings();
            }}
            className="text-[11px] font-bold text-[var(--info)] hover:underline cursor-pointer"
          >
            {t(lang, "emu.openAllSettings", { engine: engineName })}
          </button>
          {overrideCount > 0 && (
            <button
              type="button"
              disabled={saving}
              onClick={handleReset}
              className="inline-flex items-center gap-1 text-[11px] font-bold text-[var(--accent-text)] hover:underline cursor-pointer"
            >
              <RotateCcw className="w-3 h-3" />
              {t(lang, "emu.resetGameOverrides", { count: overrideCount })}
            </button>
          )}
        </div>
      </div>

      {/* Per-game quick override list */}
      <div className="space-y-2">
        {perGameFields.map((field) => {
          if (field.visibleWhen && !field.visibleWhen(effective)) return null;
          const isCustom = Object.prototype.hasOwnProperty.call(
            overrides,
            field.key
          );
          const val = effective[field.key];

          if (field.kind === "toggle") {
            return (
              <label
                key={field.key}
                className="flex items-center justify-between gap-3 py-2.5 px-3 rounded-2xl cursor-pointer"
                style={{
                  background: "var(--bg-canvas)",
                  border: isCustom
                    ? "1px solid rgba(255,107,74,0.4)"
                    : "1px solid var(--border-subtle)",
                }}
              >
                <span className="text-xs font-semibold flex items-center gap-1.5">
                  {isCustom && (
                    <span className="w-1.5 h-1.5 rounded-full bg-[#FF6B4A]" />
                  )}
                  {t(lang, field.labelKey)}
                </span>
                <input
                  type="checkbox"
                  checked={Boolean(val)}
                  onChange={(e) => {
                    sounds.tick();
                    setOverride(field.key, e.target.checked);
                  }}
                  className="accent-[#FF6B4A] w-4 h-4 cursor-pointer"
                />
              </label>
            );
          }

          if (field.kind === "range") {
            const num = typeof val === "number" ? val : field.min ?? 0;
            const min = field.min ?? 0;
            const max = field.max ?? 100;
            const step = field.step ?? 1;
            const displayVal =
              num === 0 && field.zeroLabelKey
                ? t(lang, field.zeroLabelKey)
                : `${num}${field.unit ?? ""}`;
            return (
              <div
                key={field.key}
                className="p-3 rounded-2xl space-y-2"
                style={{
                  background: "var(--bg-canvas)",
                  border: isCustom
                    ? "1px solid rgba(255,107,74,0.4)"
                    : "1px solid var(--border-subtle)",
                }}
              >
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold flex items-center gap-1.5">
                    {isCustom && (
                      <span className="w-1.5 h-1.5 rounded-full bg-[#FF6B4A]" />
                    )}
                    {t(lang, field.labelKey)}
                  </span>
                  <span className="text-xs font-mono font-bold text-[var(--accent-text)]">
                    {displayVal}
                  </span>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    disabled={num <= min}
                    onClick={() => {
                      sounds.tick();
                      setOverride(field.key, Math.max(min, num - step));
                    }}
                    className="w-6 h-6 rounded-lg flex items-center justify-center cursor-pointer disabled:opacity-40"
                    style={{
                      background: "var(--bg-surface)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <Minus className="w-3 h-3" />
                  </button>
                  <input
                    type="range"
                    min={min}
                    max={max}
                    step={step}
                    value={num}
                    onChange={(e) =>
                      setOverride(field.key, Number(e.target.value))
                    }
                    className="flex-1 accent-[#FF6B4A] cursor-pointer"
                  />
                  <button
                    type="button"
                    disabled={num >= max}
                    onClick={() => {
                      sounds.tick();
                      setOverride(field.key, Math.min(max, num + step));
                    }}
                    className="w-6 h-6 rounded-lg flex items-center justify-center cursor-pointer disabled:opacity-40"
                    style={{
                      background: "var(--bg-surface)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <Plus className="w-3 h-3" />
                  </button>
                </div>
              </div>
            );
          }

          return (
            <div
              key={field.key}
              className="flex items-center justify-between gap-2 py-2 px-3 rounded-2xl"
              style={{
                background: "var(--bg-canvas)",
                border: isCustom
                  ? "1px solid rgba(255,107,74,0.4)"
                  : "1px solid var(--border-subtle)",
              }}
            >
              <span className="text-xs font-semibold flex items-center gap-1.5">
                {isCustom && (
                  <span className="w-1.5 h-1.5 rounded-full bg-[#FF6B4A]" />
                )}
                {t(lang, field.labelKey)}
              </span>
              <select
                value={String(val ?? "")}
                onChange={(e) => {
                  sounds.tick();
                  setOverride(field.key, e.target.value);
                }}
                className="text-xs font-bold rounded-xl px-2 py-1 cursor-pointer max-w-[55%]"
                style={{
                  background: "var(--bg-surface)",
                  color: "var(--text-primary)",
                  border: "1px solid var(--border-strong)",
                }}
              >
                {(field.options ?? []).map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {optionText(lang, opt)}
                  </option>
                ))}
              </select>
            </div>
          );
        })}
      </div>
    </div>
  );
};
