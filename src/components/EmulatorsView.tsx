import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Check,
  CheckCircle2,
  Download,
  ExternalLink,
  FolderOpen,
  KeyRound,
  Loader2,
  Minus,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  ShieldAlert,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { PROGRAM_EXTENSIONS } from "../lib/system";
import {
  DEFAULT_EMULATOR_SETTINGS,
  EMULATOR_SCHEMA,
  PLATFORM_ACCENT,
  PLATFORM_TO_EMULATOR_KEY,
  mergeEmulatorSettings,
  type EmuOptionChoice,
  type EmuSettingField,
  type EmulatorKey,
} from "../lib/emulators";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import {
  EMULATED_PLATFORMS,
  EMULATION_ENGINES,
  PLATFORM_TITLES,
  type Platform,
} from "../lib/platforms";
import { sounds } from "../lib/sounds";
import type {
  EmulatorSettingsConfig,
  EmulatorStatus,
  LichiiReleaseInfo,
} from "../types/mango";

interface EmulatorsViewProps {
  lang: Lang;
  settings: EmulatorSettingsConfig;
  initialPlatform?: Platform;
  onSaveSettings: (
    next: EmulatorSettingsConfig,
    console?: Platform
  ) => Promise<void>;
  onToast: (msg: string) => void;
}

function optionText(lang: Lang, opt: EmuOptionChoice): string {
  return opt.labelKey ? t(lang, opt.labelKey) : opt.raw ?? opt.value;
}

export const EmulatorsView: React.FC<EmulatorsViewProps> = ({
  lang,
  settings,
  initialPlatform,
  onSaveSettings,
  onToast,
}) => {
  const platforms = EMULATED_PLATFORMS;
  const [selected, setSelected] = useState<Platform>(() =>
    initialPlatform && platforms.includes(initialPlatform)
      ? initialPlatform
      : platforms[0] ?? "N64"
  );
  const [statuses, setStatuses] = useState<EmulatorStatus[]>([]);
  const [engineReleases, setEngineReleases] = useState<
    Partial<Record<Platform, LichiiReleaseInfo>>
  >({});
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const normalized = useMemo(() => mergeEmulatorSettings(settings), [settings]);
  const emuKey: EmulatorKey = PLATFORM_TO_EMULATOR_KEY[selected];
  const current = normalized[emuKey] as unknown as Record<string, unknown>;
  const groups = EMULATOR_SCHEMA[selected] ?? [];
  const status = useMemo(
    () => statuses.find((s) => s.console === selected) ?? null,
    [statuses, selected]
  );

  const loadStatuses = useCallback(() => {
    api
      .getEmulatorStatuses()
      .then(setStatuses)
      .catch(() => {});
  }, []);

  useEffect(() => {
    loadStatuses();
  }, [loadStatuses]);

  const updateField = async (key: string, value: unknown) => {
    const nextSection = { ...current, [key]: value };
    const nextAll: EmulatorSettingsConfig = {
      ...normalized,
      [emuKey]: nextSection,
    } as EmulatorSettingsConfig;
    setSaving(true);
    try {
      await onSaveSettings(nextAll, selected);
    } finally {
      setSaving(false);
    }
  };

  const handleResetConsole = async () => {
    sounds.back();
    const nextAll: EmulatorSettingsConfig = {
      ...normalized,
      [emuKey]: { ...DEFAULT_EMULATOR_SETTINGS[emuKey] },
    } as EmulatorSettingsConfig;
    setSaving(true);
    try {
      await onSaveSettings(nextAll, selected);
      onToast(
        t(lang, "emu.resetDone", {
          engine: EMULATION_ENGINES[selected] ?? selected,
        })
      );
    } finally {
      setSaving(false);
    }
  };

  const handleInstallEngine = async () => {
    sounds.confirm();
    setBusyAction("install");
    try {
      await api.installEmulationEngine(selected);
      loadStatuses();
      // Immediately persist current Mango settings into the freshly installed engine
      await onSaveSettings(normalized, selected);
      onToast(
        t(lang, "emu.installedToast", {
          engine: EMULATION_ENGINES[selected] ?? selected,
        })
      );
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleSyncKeys = async () => {
    sounds.tick();
    setBusyAction("keys");
    try {
      const refreshed = await api.syncSwitchKeys();
      setStatuses(refreshed);
      const st = refreshed.find((s) => s.console === selected);
      onToast(
        st?.has_keys
          ? t(lang, "emu.keysSynced")
          : t(lang, "emu.keysNotFound")
      );
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusyAction(null);
    }
  };

  const canCheckRelease =
    selected === "Switch 2" ||
    selected === "Wii U" ||
    selected === "N64" ||
    selected === "SNES";
  const selectedRelease = engineReleases[selected] ?? null;

  const handleCheckEngineUpdate = async () => {
    sounds.tick();
    setBusyAction("check-engine");
    const engineName = EMULATION_ENGINES[selected] ?? selected;
    try {
      const info = await api.checkEmulatorUpdate(selected);
      setEngineReleases((prev) => ({ ...prev, [selected]: info }));
      if (!info.has_update) {
        onToast(
          t(lang, "emu.buildUpToDate", {
            engine: engineName,
            version: info.current,
          })
        );
      }
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleUpdateLichii = async () => {
    sounds.confirm();
    setBusyAction("update-lichii");
    try {
      const info = await api.updateLichiiEngine();
      setEngineReleases((prev) => ({ ...prev, "Switch 2": info }));
      loadStatuses();
      await onSaveSettings(normalized, "Switch 2");
      onToast(
        t(lang, "emu.buildUpdated", {
          engine: "Lichii",
          version: info.latest,
        })
      );
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleOpenFolder = async (kind: "keys" | "firmware") => {
    sounds.tick();
    try {
      await api.openEmulatorFolder(selected, kind);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    }
  };

  const handlePickCustomExe = async () => {
    sounds.tick();
    const engineName = EMULATION_ENGINES[selected] ?? selected;
    const picked = await api.pickFile(
      t(lang, "emu.customExeTitle", { engine: engineName }),
      PROGRAM_EXTENSIONS
    );
    if (!picked) return;
    await updateField("custom_exe", picked);
    loadStatuses();
  };

  const handleClearCustomExe = async () => {
    sounds.back();
    await updateField("custom_exe", null);
    loadStatuses();
  };

  const renderField = (field: EmuSettingField) => {
    if (field.visibleWhen && !field.visibleWhen(current)) return null;
    const rawVal = current[field.key];

    if (field.kind === "toggle") {
      const checked = Boolean(rawVal);
      return (
        <button
          key={field.key}
          type="button"
          role="switch"
          aria-checked={checked}
          onClick={() => {
            sounds.tick();
            updateField(field.key, !checked);
          }}
          className="w-full flex items-center justify-between gap-3 py-2.5 px-3 rounded-2xl cursor-pointer transition-colors hover:bg-[var(--hover-bg)] text-left"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <span className="text-xs font-semibold">{t(lang, field.labelKey)}</span>
          <span
            className="w-9 h-5 rounded-full p-0.5 flex items-center shrink-0 transition-colors"
            style={{
              background: checked ? "var(--accent-solid)" : "var(--border-strong)",
            }}
          >
            <span
              className={`w-4 h-4 rounded-full bg-white shadow-sm transition-transform ${
                checked ? "translate-x-4" : "translate-x-0"
              }`}
            />
          </span>
        </button>
      );
    }

    if (field.kind === "range") {
      const num = typeof rawVal === "number" ? rawVal : field.min ?? 0;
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
            border: "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex items-center justify-between gap-2">
            <span className="text-xs font-semibold">{t(lang, field.labelKey)}</span>
            <span
              className="text-xs font-mono font-bold px-2 py-0.5 rounded-full"
              style={{
                background: "rgba(255,107,74,0.14)",
                color: "var(--accent-text)",
              }}
            >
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
                updateField(field.key, Math.max(min, num - step));
              }}
              className="w-7 h-7 rounded-xl flex items-center justify-center cursor-pointer disabled:opacity-40"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <Minus className="w-3.5 h-3.5" />
            </button>
            <input
              type="range"
              min={min}
              max={max}
              step={step}
              value={num}
              onChange={(e) => updateField(field.key, Number(e.target.value))}
              className="flex-1 accent-[#FF6B4A] cursor-pointer"
            />
            <button
              type="button"
              aria-label="+"
              disabled={num >= max}
              onClick={() => {
                sounds.tick();
                updateField(field.key, Math.min(max, num + step));
              }}
              className="w-7 h-7 rounded-xl flex items-center justify-center cursor-pointer disabled:opacity-40"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <Plus className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      );
    }

    if (field.kind === "select") {
      const strVal = String(rawVal ?? "");
      return (
        <div
          key={field.key}
          className="flex items-center justify-between gap-3 py-2 px-3 rounded-2xl"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <span className="text-xs font-semibold shrink-0">
            {t(lang, field.labelKey)}
          </span>
          <select
            value={strVal}
            onChange={(e) => {
              sounds.tick();
              updateField(field.key, e.target.value);
            }}
            className="text-xs font-bold rounded-xl px-2.5 py-1.5 cursor-pointer max-w-[60%]"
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
    }

    // Pills
    const strVal = String(rawVal ?? "");
    return (
      <div
        key={field.key}
        className="p-3 rounded-2xl space-y-2"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div className="text-xs font-semibold">{t(lang, field.labelKey)}</div>
        <div className="flex flex-wrap gap-1.5">
          {(field.options ?? []).map((opt) => {
            const active = strVal === opt.value;
            return (
              <button
                key={opt.value}
                type="button"
                onClick={() => {
                  if (active) return;
                  sounds.tick();
                  updateField(field.key, opt.value);
                }}
                className="px-3 py-1 rounded-full text-[11px] font-bold cursor-pointer transition-all"
                style={
                  active
                    ? {
                        background: "var(--accent-gradient)",
                        color: "#fff",
                      }
                    : {
                        background: "var(--bg-surface)",
                        color: "var(--text-secondary)",
                        border: "1px solid var(--border-subtle)",
                      }
                }
              >
                {optionText(lang, opt)}
              </button>
            );
          })}
        </div>
      </div>
    );
  };

  const isSwitch = selected === "Switch 2" || selected === "Switch";

  return (
    <div className="space-y-5">
      {/* Console selector pill strip */}
      <div className="flex flex-wrap items-center gap-2">
        {platforms.map((platform) => {
          const active = platform === selected;
          const engine = EMULATION_ENGINES[platform] ?? platform;
          const st = statuses.find((s) => s.console === platform);
          return (
            <button
              key={platform}
              type="button"
              onClick={() => {
                sounds.tick();
                setSelected(platform);
              }}
              className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-2 cursor-pointer transition-all"
              style={
                active
                  ? {
                      background: "var(--accent-gradient)",
                      color: "#fff",
                    }
                  : {
                      background: "var(--bg-canvas)",
                      color: "var(--text-secondary)",
                      border: "1px solid var(--border-subtle)",
                    }
              }
            >
              <span
                className="w-2 h-2 rounded-full shrink-0"
                style={{
                  background: active ? "#fff" : PLATFORM_ACCENT[platform],
                }}
              />
              <span>{platform}</span>
              <span
                className="text-[10px] font-semibold opacity-80"
              >
                · {engine}
              </span>
              {st?.installed && (
                <Check className="w-3 h-3 shrink-0 opacity-90" />
              )}
            </button>
          );
        })}
      </div>

      {/* Selected emulator status & actions bar */}
      <div
        className="rounded-3xl p-4 flex flex-wrap items-center justify-between gap-3"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div className="space-y-1 min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-sm font-extrabold">
              {PLATFORM_TITLES[selected]}
            </span>
            <span
              className="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-bold"
              style={{
                background: "var(--bg-surface)",
                color: "var(--text-primary)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <span
                className="w-2 h-2 rounded-full shrink-0"
                style={{ background: PLATFORM_ACCENT[selected] }}
              />
              <span>
                {status?.engine_name ?? EMULATION_ENGINES[selected]}
                {status?.version ? ` · ${status.version}` : ""}
              </span>
            </span>
            {status && (
              <span
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold"
                style={
                  status.installed
                    ? {
                        background: "rgba(34,197,94,0.14)",
                        color: "var(--success)",
                      }
                    : {
                        background: "rgba(245,158,11,0.14)",
                        color: "var(--warning)",
                      }
                }
              >
                {status.installed ? (
                  <>
                    <CheckCircle2 className="w-3 h-3" />
                    {t(lang, "emu.installed")}
                  </>
                ) : (
                  t(lang, "emu.notInstalled")
                )}
              </span>
            )}
            {isSwitch && status?.installed && (
              <>
                <span
                  className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold"
                  style={
                    status.has_keys
                      ? {
                          background: "rgba(34,197,94,0.14)",
                          color: "var(--success)",
                        }
                      : {
                          background: "rgba(245,158,11,0.14)",
                          color: "var(--warning)",
                        }
                  }
                >
                  {status.has_keys ? (
                    <KeyRound className="w-3 h-3" />
                  ) : (
                    <ShieldAlert className="w-3 h-3" />
                  )}
                  {status.has_keys
                    ? t(lang, "emu.keysReady")
                    : t(lang, "emu.keysMissing")}
                </span>
                <span
                  className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold"
                  style={
                    status.has_firmware
                      ? {
                          background: "rgba(34,197,94,0.14)",
                          color: "var(--success)",
                        }
                      : {
                          background: "var(--bg-surface)",
                          color: "var(--text-muted)",
                        }
                  }
                >
                  {status.has_firmware
                    ? `${t(lang, "emu.firmwareReady")}${
                        status.firmware_count ? ` (${status.firmware_count})` : ""
                      }`
                    : t(lang, "emu.firmwareMissing")}
                </span>
              </>
            )}
          </div>
          <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            {t(lang, "emu.autoSyncHint")}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {status && !status.installed && (
            <button
              type="button"
              disabled={busyAction !== null}
              onClick={handleInstallEngine}
              className="px-3.5 py-2 rounded-2xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
              style={{ background: "var(--accent-gradient)" }}
            >
              {busyAction === "install" ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Download className="w-3.5 h-3.5" />
              )}
              <span>{t(lang, "emu.installEngine")}</span>
            </button>
          )}
          {canCheckRelease && status?.installed && !status.custom_exe && (
            selectedRelease?.has_update ? (
              selected === "Switch 2" ? (
                <button
                  type="button"
                  disabled={busyAction !== null}
                  onClick={handleUpdateLichii}
                  className="px-3.5 py-2 rounded-2xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                  style={{ background: "var(--accent-gradient)" }}
                >
                  {busyAction === "update-lichii" ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Download className="w-3.5 h-3.5" />
                  )}
                  <span>
                    {t(lang, "emu.updateBuild", { version: selectedRelease.latest })}
                  </span>
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() =>
                    api
                      .openExternalUrl(selectedRelease.release_url)
                      .catch((e) => onToast(formatBackendError(lang, e)))
                  }
                  className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer"
                  style={{
                    background: "rgba(245,158,11,0.16)",
                    border: "1px solid rgba(245,158,11,0.45)",
                    color: "var(--warning)",
                  }}
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  <span>
                    {t(lang, "emu.upstreamNewer", { version: selectedRelease.latest })}
                  </span>
                </button>
              )
            ) : (
              <button
                type="button"
                disabled={busyAction !== null}
                onClick={handleCheckEngineUpdate}
                className="px-3 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                style={{
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                {busyAction === "check-engine" ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <RefreshCw className="w-3.5 h-3.5" />
                )}
                <span>{t(lang, "emu.checkBuild")}</span>
              </button>
            )
          )}
          {isSwitch && status?.installed && (
            <>
              <button
                type="button"
                disabled={busyAction !== null}
                onClick={handleSyncKeys}
                className="px-3 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
                style={{
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                {busyAction === "keys" ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <KeyRound className="w-3.5 h-3.5" />
                )}
                <span>{t(lang, "emu.syncKeys")}</span>
              </button>
              {!status.has_keys && (
                <button
                  type="button"
                  onClick={() => handleOpenFolder("keys")}
                  className="px-3 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer"
                  style={{
                    background: "rgba(245,158,11,0.14)",
                    color: "var(--warning)",
                    border: "1px solid rgba(245,158,11,0.35)",
                  }}
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  <span>{t(lang, "emu.openKeysFolder")}</span>
                </button>
              )}
              {!status.has_firmware && (
                <button
                  type="button"
                  onClick={() => handleOpenFolder("firmware")}
                  className="px-3 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer"
                  style={{
                    background: "var(--bg-surface)",
                    border: "1px solid var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  <span>{t(lang, "emu.openFirmwareFolder")}</span>
                </button>
              )}
            </>
          )}
          <button
            type="button"
            disabled={saving}
            onClick={handleResetConsole}
            className="px-3 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            <RotateCcw className="w-3.5 h-3.5" />
            <span>{t(lang, "emu.resetDefaults")}</span>
          </button>
          {saving && (
            <span
              className="inline-flex items-center gap-1 text-[11px] font-bold"
              style={{ color: "var(--accent-text)" }}
            >
              <Save className="w-3.5 h-3.5" />
              {t(lang, "emu.saving")}
            </span>
          )}
        </div>
      </div>

      {/* Optional custom executable picker for Switch 1 (Eden) / Switch 2 (Lichii) */}
      {isSwitch && (
        <div
          className="rounded-2xl px-4 py-3 flex flex-wrap items-center justify-between gap-3"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <div className="min-w-0 flex-1">
            <div className="text-xs font-bold">{t(lang, "emu.customExeLabel")}</div>
            <div
              className="text-[11px] font-mono truncate mt-0.5"
              style={{ color: "var(--text-muted)" }}
            >
              {typeof current.custom_exe === "string" && current.custom_exe
                ? current.custom_exe
                : t(lang, "emu.customExePlaceholder")}
            </div>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={handlePickCustomExe}
              className="px-3 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>{t(lang, "emu.customExePick")}</span>
            </button>
            {typeof current.custom_exe === "string" && current.custom_exe && (
              <button
                type="button"
                onClick={handleClearCustomExe}
                title={t(lang, "emu.customExeClear")}
                className="p-1.5 rounded-xl cursor-pointer"
                style={{
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-subtle)",
                  color: "var(--text-secondary)",
                }}
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        </div>
      )}

      {/* Grouped emulator option cards */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {groups.map((group) => (
          <section
            key={group.id}
            className="rounded-3xl p-4 space-y-2.5"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <h3 className="text-xs font-extrabold uppercase tracking-wider px-1" style={{ color: "var(--text-muted)" }}>
              {t(lang, group.titleKey)}
            </h3>
            <div className="space-y-2">
              {group.fields.map((field) => renderField(field))}
            </div>
          </section>
        ))}
      </div>
    </div>
  );
};
