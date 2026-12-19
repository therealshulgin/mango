import React, { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  ChevronDown,
  ChevronUp,
  ExternalLink,
  FolderOpen,
  Loader2,
  Sparkles,
  Trash2,
  Upload,
} from "lucide-react";
import { api } from "../../lib/api";
import { isDeliberateConfirm } from "../../lib/confirm";
import { topDialog } from "../../lib/dialog";
import {
  addonKind,
  addonNote,
  DLSS5_EMULATORS,
  DLSS5_LEVELS,
  dlss5LevelNote,
  dlss5Lines,
  dlss5On,
  dlss5StateLine,
  withDlss5,
} from "../../lib/dlss5";
import { formatBackendError, t, type Lang } from "../../lib/i18n";
import type { Platform } from "../../lib/platforms";
import { sounds } from "../../lib/sounds";
import type { Dlss5Level, Dlss5Status, EmulatorSettingsConfig } from "../../types/mango";

export type Dlss5BusyAction = "file" | "folder" | "clear" | null;

interface Dlss5VaultCardProps {
  lang: Lang;
  status: Dlss5Status;
  busyAction: Dlss5BusyAction;
  /** The emulators' settings, and the consoles whose emulation is on: a switch for each emulator they need */
  emulatorSettings?: EmulatorSettingsConfig;
  emulatedConsoles?: string[];
  /** False when they could not be saved: the player was told why */
  onSaveEmulatorSettings?: (next: EmulatorSettingsConfig, console?: Platform) => Promise<boolean>;
  /** The vault as it is after an add-on was switched, or the intensity set */
  onStatus?: (next: Dlss5Status) => void;
  /** Asks again what the vault holds: a change stopped half-way */
  onRefresh?: () => void;
  /** What the last import could not open or keep */
  notes?: string[];
  onImportFile: () => void;
  onImportFolder: () => void;
  /** Files or folders dropped on the card */
  onImportPaths?: (paths: string[]) => void;
  onClear: () => void;
  onToast: (msg: string) => void;
}

const RESHADE_LINK = "https://reshade.me/#download";

/** A switch as the emulators' pages draw it. */
const Switch: React.FC<{
  label: string;
  sub?: string;
  checked: boolean;
  disabled?: boolean;
  onToggle: () => void;
}> = ({ label, sub, checked, disabled, onToggle }) => (
  <button
    type="button"
    role="switch"
    aria-checked={checked}
    // Never `disabled` for the moment it takes: the keyboard would lose its place (I-17)
    aria-disabled={disabled}
    onClick={disabled ? undefined : onToggle}
    className="w-full flex items-center justify-between gap-3 py-2 px-3 rounded-2xl cursor-pointer transition-colors hover:bg-[var(--hover-bg)] text-left aria-disabled:opacity-50"
    style={{ background: "var(--bg-canvas)", border: "1px solid var(--border-subtle)" }}
  >
    <span className="min-w-0">
      <span className="block text-xs font-semibold">{label}</span>
      {sub && (
        <span className="block text-[10px] leading-snug mt-0.5" style={{ color: "var(--text-muted)" }}>
          {sub}
        </span>
      )}
    </span>
    <span
      className="w-9 h-5 rounded-full p-0.5 flex items-center shrink-0 transition-colors"
      style={{ background: checked ? "var(--accent-solid)" : "var(--border-strong)" }}
    >
      <span
        className={`w-4 h-4 rounded-full bg-white shadow-sm transition-transform ${
          checked ? "translate-x-4" : "translate-x-0"
        }`}
      />
    </span>
  </button>
);

/** DLSS 5 in the settings (Graphics): what the vault holds, the emulators it runs in, the add-ons brought. */
export const Dlss5VaultCard: React.FC<Dlss5VaultCardProps> = ({
  lang,
  status,
  busyAction,
  emulatorSettings,
  emulatedConsoles,
  onSaveEmulatorSettings,
  onStatus,
  onRefresh,
  notes = [],
  onImportFile,
  onImportFolder,
  onImportPaths,
  onClear,
  onToast,
}) => {
  const [guideOpen, setGuideOpen] = useState(false);
  const [addonsOpen, setAddonsOpen] = useState(false);
  const [confirmClear, setConfirmClear] = useState(false);
  const [switching, setSwitching] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const armedAtRef = useRef(0);
  const timerRef = useRef<number | null>(null);
  const rootRef = useRef<HTMLElement | null>(null);
  const busy = busyAction !== null;
  const busyRef = useRef(busy);
  const importRef = useRef(onImportPaths);
  useEffect(() => {
    busyRef.current = busy;
    importRef.current = onImportPaths;
  });

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    };
  }, []);

  // Files dropped on the window while the card is shown are imported, as the mods tab takes its own
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const canTake = () =>
      !disposed &&
      !busyRef.current &&
      importRef.current !== undefined &&
      Boolean(rootRef.current && topDialog()?.contains(rootRef.current));
    try {
      getCurrentWebview()
        .onDragDropEvent((event) => {
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") {
            if (canTake()) setDragging(true);
          } else if (payload.type === "leave") {
            setDragging(false);
          } else if (payload.type === "drop") {
            setDragging(false);
            const paths = payload.paths ?? [];
            if (canTake() && paths.length > 0) importRef.current?.(paths);
          }
        })
        .then((fn) => {
          if (disposed) fn();
          else unlisten = fn;
        })
        .catch(() => {});
    } catch {
      // Outside Mango's window: nothing is dropped
    }
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const lines = dlss5Lines(lang, status);
  const consoles = emulatedConsoles ?? [];
  const emulators = emulatorSettings
    ? DLSS5_EMULATORS.filter((e) => e.consoles.some((c) => consoles.includes(c)))
    : [];
  const addons = status.addons ?? [];
  const levelNote = dlss5LevelNote(lang, status.level);
  const hasVaultFiles =
    typeof status.has_vault_files === "boolean"
      ? status.has_vault_files
      : status.reshade.present || status.dfc.file_count > 0 || status.ngx_dlssnr.present;

  const handleEmulator = async (key: (typeof DLSS5_EMULATORS)[number]) => {
    if (!emulatorSettings || !onSaveEmulatorSettings) return;
    const platform = key.consoles.find((c) => consoles.includes(c)) ?? key.consoles[0];
    const on = dlss5On(emulatorSettings, key.key, platform);
    sounds.tick();
    const { next, toVulkan } = withDlss5(emulatorSettings, key.key, !on);
    setSwitching(key.key);
    try {
      const saved = await onSaveEmulatorSettings(next, platform);
      if (saved && toVulkan) onToast(t(lang, "dlss5.toVulkan", { name: key.name }));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setSwitching(null);
    }
  };

  const handleAddon = async (id: string, enabled: boolean) => {
    sounds.tick();
    setSwitching(`addon:${id}`);
    try {
      const next = await api.setDlss5Addon(id, enabled);
      onStatus?.(next);
    } catch (e) {
      onToast(formatBackendError(lang, e));
      onRefresh?.();
    } finally {
      setSwitching(null);
    }
  };

  const handleLevel = async (level: Dlss5Level) => {
    sounds.tick();
    setSwitching("level");
    try {
      onStatus?.(await api.setDlss5Level(level));
    } catch (e) {
      onToast(formatBackendError(lang, e));
      onRefresh?.();
    } finally {
      setSwitching(null);
    }
  };

  const handleClearClick = () => {
    if (!confirmClear) {
      sounds.tick();
      armedAtRef.current = Date.now();
      setConfirmClear(true);
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => {
        setConfirmClear(false);
        timerRef.current = null;
      }, 3500);
      return;
    }
    if (!isDeliberateConfirm(armedAtRef.current)) return;
    setConfirmClear(false);
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    onClear();
  };

  return (
    <section
      ref={rootRef}
      data-dlss5-vault="true"
      className="rounded-3xl p-5 space-y-4"
      style={{
        background: "var(--bg-surface)",
        border: dragging
          ? "1px dashed var(--accent-solid)"
          : status.ready
            ? "1px solid rgba(34, 197, 94, 0.3)"
            : "1px solid var(--border-subtle)",
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-center gap-2.5 min-w-0">
          <div
            className="w-8 h-8 rounded-2xl flex items-center justify-center shrink-0"
            style={{
              background: status.ready ? "rgba(34, 197, 94, 0.16)" : "rgba(168, 85, 247, 0.16)",
              color: status.ready ? "var(--success)" : "var(--violet)",
            }}
          >
            <Sparkles className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <h2 className="text-sm font-extrabold">{t(lang, "dlss5.title")}</h2>
            <p
              data-dlss5-state="true"
              className="text-[11px] font-semibold mt-0.5"
              style={{ color: status.ready ? "var(--success)" : "var(--warning)" }}
            >
              {dragging ? t(lang, "dlss5.dropHere") : dlss5StateLine(lang, status)}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2.5">
          <button
            type="button"
            onClick={onImportFile}
            disabled={busy}
            className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-strong)",
              color: "var(--text-primary)",
            }}
          >
            {busyAction === "file" || busyAction === "folder" ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--warning)]" />
            ) : (
              <Upload className="w-3.5 h-3.5 text-[var(--warning)]" />
            )}
            <span>{t(lang, "dlss5.import")}</span>
          </button>
          <button
            type="button"
            onClick={onImportFolder}
            disabled={busy}
            className="text-[11px] font-bold cursor-pointer hover:underline disabled:opacity-40"
            style={{ color: "var(--text-secondary)" }}
          >
            {t(lang, "dlss5.orFolder")}
          </button>
        </div>
      </div>

      <p className="text-[11px] -mt-2" style={{ color: "var(--text-muted)" }}>
        {t(lang, "dlss5.desc")}
      </p>

      {notes.length > 0 && (
        <ul
          data-dlss5-notes="true"
          className="rounded-2xl px-3 py-2 space-y-1 text-[11px] leading-snug"
          style={{ background: "var(--bg-canvas)", border: "1px solid var(--border-subtle)", color: "var(--warning)" }}
        >
          {notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
      )}

      <div className="rounded-2xl overflow-hidden" style={{ border: "1px solid var(--border-subtle)" }}>
        {lines.map((line, i) => (
          <div
            key={line.key}
            data-dlss5-line={line.key}
            className="px-3 py-2 flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5"
            style={{
              background: "var(--bg-canvas)",
              borderTop: i > 0 ? "1px solid var(--border-subtle)" : undefined,
            }}
          >
            <span className="text-xs font-semibold flex items-center gap-2">
              <span
                className="w-1.5 h-1.5 rounded-full shrink-0"
                style={{ background: line.ok ? "var(--success)" : "var(--warning)" }}
              />
              {line.label}
            </span>
            <span
              className="text-[11px] font-mono font-semibold text-right"
              style={{ color: line.ok ? "var(--text-secondary)" : "var(--warning)" }}
            >
              {line.value}
            </span>
            {line.note && (
              <span className="w-full text-[10px] pl-3.5" style={{ color: "var(--text-muted)" }}>
                {line.note}
              </span>
            )}
          </div>
        ))}
      </div>

      {emulators.length > 0 && emulatorSettings && (
        <div className="space-y-1.5">
          <h3 className="text-[11px] font-extrabold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
            {t(lang, "dlss5.emulators")}
          </h3>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
            {emulators.map((emulator) => {
              const platform = emulator.consoles.find((c) => consoles.includes(c)) ?? emulator.consoles[0];
              const on = dlss5On(emulatorSettings, emulator.key, platform);
              return (
                <Switch
                  key={emulator.key}
                  label={emulator.name}
                  sub={on && emulator.key === "lichii" ? t(lang, "dlss5.lichiiFrameGen") : undefined}
                  checked={on}
                  disabled={switching !== null || !onSaveEmulatorSettings}
                  onToggle={() => void handleEmulator(emulator)}
                />
              );
            })}
          </div>
        </div>
      )}

      {status.level && (
        <div data-dlss5-level={status.level} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1.5">
          <div className="min-w-0">
            <h3 className="text-[11px] font-extrabold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
              {t(lang, "dlss5.intensity")}
            </h3>
            {levelNote && (
              <p className="text-[10px] leading-snug mt-0.5" style={{ color: "var(--text-muted)" }}>
                {levelNote}
              </p>
            )}
          </div>
          <div
            role="group"
            aria-label={t(lang, "dlss5.intensity")}
            className="flex p-0.5 rounded-full gap-0.5"
            style={{ background: "var(--bg-canvas)", border: "1px solid var(--border-subtle)" }}
          >
            {DLSS5_LEVELS.map(({ level, label }) => {
              const active = status.level === level;
              return (
                <button
                  key={level}
                  type="button"
                  aria-pressed={active}
                  aria-disabled={switching !== null || busy}
                  onClick={() => {
                    if (switching === null && !busy) void handleLevel(level);
                  }}
                  className="px-3.5 py-1 rounded-full text-[11px] font-bold cursor-pointer transition-all aria-disabled:opacity-50"
                  style={
                    active
                      ? {
                          background: "var(--bg-surface-hover)",
                          color: "var(--text-primary)",
                          boxShadow: "inset 0 0 0 1px var(--border-strong)",
                        }
                      : { color: "var(--text-secondary)" }
                  }
                >
                  {t(lang, label)}
                </button>
              );
            })}
          </div>
        </div>
      )}

      {addons.length > 0 && (
        <div className="space-y-1.5">
          <button
            type="button"
            aria-expanded={addonsOpen}
            onClick={() => {
              sounds.tick();
              setAddonsOpen((prev) => !prev);
            }}
            className="inline-flex items-center gap-1 text-[11px] font-extrabold uppercase tracking-wider cursor-pointer hover:underline"
            style={{ color: "var(--text-muted)" }}
          >
            {addonsOpen ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
            <span>{t(lang, "dlss5.addons", { count: addons.length })}</span>
          </button>
          {addonsOpen && (
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
              {addons.map((addon) => {
                const note = addonNote(lang, status, addon);
                return (
                  <Switch
                    key={addon.id}
                    label={addon.id}
                    sub={note ? `${addonKind(lang, addon)} - ${note}` : addonKind(lang, addon)}
                    checked={addon.enabled}
                    disabled={switching !== null || busy}
                    onToggle={() => void handleAddon(addon.id, !addon.enabled)}
                  />
                );
              })}
            </div>
          )}
        </div>
      )}

      <div
        className="pt-2.5 flex flex-wrap items-center justify-between gap-2"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <div className="flex flex-wrap items-center gap-3">
          <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            {t(lang, "dlss5.inGame")}
          </span>
          <button
            type="button"
            aria-expanded={guideOpen}
            aria-controls="dlss5-guide-panel"
            onClick={() => {
              sounds.tick();
              setGuideOpen((prev) => !prev);
            }}
            className="inline-flex items-center gap-1 text-[11px] font-bold cursor-pointer hover:underline"
            style={{ color: "var(--text-secondary)" }}
          >
            {guideOpen ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
            <span>{t(lang, "dlss5.guideToggle")}</span>
          </button>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => {
              sounds.tick();
              api.openFolder(status.vault_dir).catch((e) => onToast(formatBackendError(lang, e)));
            }}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-xl text-[11px] font-semibold cursor-pointer hover:brightness-110"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            <FolderOpen className="w-3 h-3" />
            <span>{t(lang, "dlss5.openVault")}</span>
          </button>

          {hasVaultFiles && (
            <button
              type="button"
              disabled={busy}
              onClick={handleClearClick}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-xl text-[11px] font-semibold cursor-pointer hover:brightness-110 disabled:opacity-40"
              style={
                confirmClear
                  ? {
                      background: "rgba(239, 68, 68, 0.16)",
                      border: "1px solid rgba(239, 68, 68, 0.45)",
                      color: "var(--danger)",
                    }
                  : {
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                      color: "var(--text-secondary)",
                    }
              }
            >
              {busyAction === "clear" ? <Loader2 className="w-3 h-3 animate-spin" /> : <Trash2 className="w-3 h-3" />}
              <span>{confirmClear ? t(lang, "dlss5.clearConfirm") : t(lang, "dlss5.clearVault")}</span>
            </button>
          )}
        </div>
      </div>

      {guideOpen && (
        <div
          id="dlss5-guide-panel"
          className="rounded-2xl p-3 space-y-2 text-[11px] leading-relaxed"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          <p>{t(lang, "dlss5.guideBody")}</p>
          <button
            type="button"
            onClick={() => {
              sounds.tick();
              api.openExternalUrl(RESHADE_LINK).catch((e) => onToast(formatBackendError(lang, e)));
            }}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[11px] font-bold cursor-pointer hover:brightness-110"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
              color: "var(--info)",
            }}
          >
            <ExternalLink className="w-3 h-3" />
            <span>ReShade Add-on</span>
          </button>
        </div>
      )}
    </section>
  );
};
