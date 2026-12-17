import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, Minus, Plus, RotateCcw, SlidersHorizontal } from "lucide-react";
import { api } from "../../lib/api";
import {
  EMULATOR_SCHEMA,
  PLATFORM_TO_EMULATOR_KEY,
  hasLichiiDlss5Conflict,
  isVulkanBackendForPlatform,
  mergeEmulatorSettings,
  type EmuOptionChoice,
  type EmuSettingField,
} from "../../lib/emulators";
import { t, type Lang } from "../../lib/i18n";
import { EMULATION_ENGINES, type Platform } from "../../lib/platforms";
import { sounds } from "../../lib/sounds";
import { LINUX } from "../../lib/system";
import type {
  Dlss5Status,
  EmulatorSettingsConfig,
  GameEntry,
  GlobalGraphicsConfig,
} from "../../types/mango";

interface EmulatorGameTabProps {
  game: GameEntry;
  lang: Lang;
  emulatorSettings: EmulatorSettingsConfig;
  globalGraphics?: GlobalGraphicsConfig;
  onToggleGlobalGraphics: (enabled: boolean) => void;
  onSaveOverrides: (overrides: Record<string, unknown> | null) => Promise<void>;
  onOpenEmulatorSettings: () => void;
  onOpenGlobalGraphics: () => void;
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
  globalGraphics,
  onToggleGlobalGraphics,
  onSaveOverrides,
  onOpenEmulatorSettings,
  onOpenGlobalGraphics,
  onClose,
}) => {
  const platform = game.platform as Platform;
  const emuKey = PLATFORM_TO_EMULATOR_KEY[platform];
  const engineName = EMULATION_ENGINES[platform] ?? game.platform;
  const [saving, setSaving] = useState(false);
  const [dlss5Status, setDlss5Status] = useState<Dlss5Status | null>(null);

  useEffect(() => {
    if (LINUX) return;
    let cancelled = false;
    const load = () => {
      api
        .inspectDlss5()
        .then((st) => {
          if (!cancelled) setDlss5Status(st);
        })
        .catch(() => {});
    };
    load();
    window.addEventListener("focus", load);
    return () => {
      cancelled = true;
      window.removeEventListener("focus", load);
    };
  }, [game.id]);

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
  const latestOverridesRef = useRef<Record<string, unknown>>(overrides);
  const baseValuesRef = useRef<Record<string, unknown>>(baseValues);
  baseValuesRef.current = baseValues;
  const onSaveOverridesRef = useRef(onSaveOverrides);
  onSaveOverridesRef.current = onSaveOverrides;
  const [rangeDraft, setRangeDraft] = useState<Record<string, number>>({});
  const pendingRangesRef = useRef<Map<string, { timer: number; value: number }>>(new Map());

  // Saves on their way: the game the backend sends back for an earlier one must not undo the
  // changes made since, which the next change would then send without them
  const savingCountRef = useRef(0);
  useEffect(() => {
    if (savingCountRef.current === 0) latestOverridesRef.current = overrides;
  }, [overrides]);

  const effective = useMemo(
    () => ({ ...baseValues, ...overrides, ...rangeDraft }),
    [baseValues, overrides, rangeDraft]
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

  const commitOverrides = useCallback(async (next: Record<string, unknown>) => {
    latestOverridesRef.current = next;
    savingCountRef.current += 1;
    setSaving(true);
    try {
      await onSaveOverridesRef.current(Object.keys(next).length > 0 ? next : null);
    } finally {
      savingCountRef.current -= 1;
      setSaving(false);
    }
  }, []);

  const flushPendingRange = useCallback(
    (key?: string) => {
      const entries = key
        ? (() => {
            const item = pendingRangesRef.current.get(key);
            return item ? [[key, item] as const] : [];
          })()
        : Array.from(pendingRangesRef.current.entries());
      if (entries.length === 0) return;

      const next = { ...latestOverridesRef.current };
      for (const [k, item] of entries) {
        window.clearTimeout(item.timer);
        pendingRangesRef.current.delete(k);
        if (baseValuesRef.current[k] === item.value) {
          delete next[k];
        } else {
          next[k] = item.value;
        }
      }
      setRangeDraft((prev) => {
        const cleaned = { ...prev };
        for (const [k] of entries) delete cleaned[k];
        return cleaned;
      });
      void commitOverrides(next);
    },
    [commitOverrides]
  );

  // Flush any debounced slider changes on unmount so dragging then closing never drops them
  useEffect(() => {
    const pending = pendingRangesRef.current;
    return () => {
      const entries = Array.from(pending.entries());
      if (entries.length === 0) return;
      const next = { ...latestOverridesRef.current };
      for (const [k, item] of entries) {
        window.clearTimeout(item.timer);
        pending.delete(k);
        if (baseValuesRef.current[k] === item.value) {
          delete next[k];
        } else {
          next[k] = item.value;
        }
      }
      latestOverridesRef.current = next;
      void onSaveOverridesRef.current(Object.keys(next).length > 0 ? next : null);
    };
  }, []);

  const scheduleRangeOverride = (key: string, value: number) => {
    setRangeDraft((prev) => ({ ...prev, [key]: value }));
    const existing = pendingRangesRef.current.get(key);
    if (existing) window.clearTimeout(existing.timer);
    const timer = window.setTimeout(() => {
      flushPendingRange(key);
    }, 200);
    pendingRangesRef.current.set(key, { timer, value });
  };

  const setOverride = async (key: string, value: unknown) => {
    const existing = pendingRangesRef.current.get(key);
    if (existing) {
      window.clearTimeout(existing.timer);
      pendingRangesRef.current.delete(key);
      setRangeDraft((prev) => {
        if (!(key in prev)) return prev;
        const cleaned = { ...prev };
        delete cleaned[key];
        return cleaned;
      });
    }
    const next = { ...latestOverridesRef.current };
    if (baseValuesRef.current[key] === value) {
      delete next[key];
    } else {
      next[key] = value;
    }
    await commitOverrides(next);
  };

  const handleReset = async () => {
    sounds.back();
    for (const [k, item] of Array.from(pendingRangesRef.current.entries())) {
      window.clearTimeout(item.timer);
      pendingRangesRef.current.delete(k);
    }
    setRangeDraft({});
    await commitOverrides({});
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
            const checked = Boolean(val);
            const showDlss5Inline =
              field.key === "dlss5" &&
              !LINUX &&
              checked &&
              isVulkanBackendForPlatform(platform, effective);
            const dlss5NeedsPack =
              showDlss5Inline && dlss5Status !== null && !dlss5Status.ready;
            const dlss5LichiiConflict =
              showDlss5Inline &&
              platform === "Switch 2" &&
              hasLichiiDlss5Conflict(
                effective,
                globalGraphics,
                game.use_global_graphics
              );
            return (
              <div key={field.key} className="space-y-1.5">
                <button
                  type="button"
                  role="switch"
                  aria-checked={checked}
                  onClick={() => {
                    sounds.tick();
                    setOverride(field.key, !checked);
                  }}
                  className="w-full flex items-center justify-between gap-3 py-2.5 px-3 rounded-2xl cursor-pointer transition-colors hover:bg-[var(--hover-bg)] text-left"
                  style={{
                    background: "var(--bg-canvas)",
                    border: isCustom
                      ? "1px solid rgba(255,107,74,0.4)"
                      : "1px solid var(--border-subtle)",
                  }}
                >
                  <span className="min-w-0">
                    <span className="text-xs font-semibold flex items-center gap-1.5">
                      {isCustom && (
                        <span className="w-1.5 h-1.5 rounded-full bg-[#FF6B4A]" />
                      )}
                      {t(lang, field.labelKey)}
                    </span>
                    {field.helpKey && (
                      <span
                        className="block text-[10px] leading-snug mt-0.5"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {t(lang, field.helpKey)}
                      </span>
                    )}
                  </span>
                  <span
                    className="w-9 h-5 rounded-full p-0.5 flex items-center shrink-0 transition-colors"
                    style={{
                      background: checked
                        ? "var(--accent-solid)"
                        : "var(--border-strong)",
                    }}
                  >
                    <span
                      className={`w-4 h-4 rounded-full bg-white shadow-sm transition-transform ${
                        checked ? "translate-x-4" : "translate-x-0"
                      }`}
                    />
                  </span>
                </button>
                {dlss5NeedsPack && (
                  <div
                    className="rounded-xl p-2.5 flex items-center justify-between gap-2"
                    style={{
                      background: "rgba(245, 158, 11, 0.1)",
                      border: "1px solid rgba(245, 158, 11, 0.35)",
                    }}
                  >
                    <span
                      className="text-[11px] font-semibold flex items-center gap-1.5"
                      style={{ color: "var(--warning)" }}
                    >
                      <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                      {t(lang, "dlss5.missingBanner")}
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        sounds.tick();
                        onClose();
                        onOpenGlobalGraphics();
                      }}
                      className="text-[11px] font-bold text-[var(--accent-text)] hover:underline shrink-0 cursor-pointer"
                    >
                      {t(lang, "dlss5.configureCta")}
                    </button>
                  </div>
                )}
                {dlss5LichiiConflict && (
                  <div
                    className="rounded-xl p-2.5 flex items-center gap-1.5 text-[11px] font-semibold"
                    style={{
                      background: "rgba(245, 158, 11, 0.1)",
                      border: "1px solid rgba(245, 158, 11, 0.35)",
                      color: "var(--warning)",
                    }}
                  >
                    <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                    <span>{t(lang, "dlss5.lichiiConflict")}</span>
                  </div>
                )}
              </div>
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
                    aria-label="-"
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
                      scheduleRangeOverride(field.key, Number(e.target.value))
                    }
                    onPointerUp={() => flushPendingRange(field.key)}
                    onKeyUp={() => flushPendingRange(field.key)}
                    onBlur={() => flushPendingRange(field.key)}
                    className="flex-1 accent-[#FF6B4A] cursor-pointer"
                  />
                  <button
                    type="button"
                    aria-label="+"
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
