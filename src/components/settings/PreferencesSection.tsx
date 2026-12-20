import React, { useEffect, useState } from "react";
import {
  Cloud,
  Download,
  FolderOpen,
  Gamepad2,
  Globe,
  MonitorUp,
  Package,
  Upload,
  WifiOff,
  X,
} from "lucide-react";
import { api } from "../../lib/api";
import { confirmsOnRight } from "../../lib/gamepad";
import { formatBackendError, t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import { LINUX } from "../../lib/system";
import type {
  LinuxEnvironment,
  MangoConfig,
  ProfileImportResult,
} from "../../types/mango";

interface PreferencesSectionProps {
  lang: Lang;
  draft: MangoConfig;
  setDraft: React.Dispatch<React.SetStateAction<MangoConfig>>;
  onBeforeExport?: () => Promise<boolean>;
  onProfileImported?: (result: ProfileImportResult) => void;
  onToast?: (msg: string) => void;
}

/** Interface language, controller layout, and the sound, launch and library switches. */
export const PreferencesSection: React.FC<PreferencesSectionProps> = ({
  lang,
  draft,
  setDraft,
  onBeforeExport,
  onProfileImported,
  onToast,
}) => {
  const [linuxEnv, setLinuxEnv] = useState<LinuxEnvironment | null>(null);
  const [addingSteam, setAddingSteam] = useState(false);
  const [profileBusy, setProfileBusy] = useState(false);

  useEffect(() => {
    if (!LINUX) return;
    api
      .getLinuxEnvironment()
      .then(setLinuxEnv)
      .catch(() => {});
  }, []);

  return (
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
            type="button"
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
          { id: "auto", label: t(lang, "set.confirmBottom") },
          { id: "nintendo", label: t(lang, "set.confirmRight") },
        ].map((opt) => (
          <button
            key={opt.id}
            type="button"
            onClick={() =>
              setDraft({ ...draft, controller_layout: opt.id })
            }
            className="flex-1 py-1.5 px-2.5 rounded-xl text-xs font-semibold cursor-pointer"
            style={
              confirmsOnRight(draft.controller_layout) === (opt.id === "nintendo")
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
      <div className="pt-1 space-y-1.5">
        <div className="text-[11px] font-semibold" style={{ color: "var(--text-muted)" }}>
          {t(lang, "set.controllerGlyphs")}
        </div>
        <div className="grid grid-cols-4 gap-1.5">
          {[
            { id: "auto", label: "Auto" },
            { id: "nintendo", label: "Switch" },
            { id: "xbox", label: "Xbox" },
            { id: "playstation", label: "PS" },
          ].map((opt) => {
            const active = (draft.controller_glyphs || "auto") === opt.id;
            return (
              <button
                key={opt.id}
                type="button"
                data-controller-glyphs={opt.id}
                onClick={() => {
                  sounds.tick();
                  setDraft({ ...draft, controller_glyphs: opt.id });
                }}
                className="py-1 px-1.5 rounded-xl text-[11px] font-bold cursor-pointer transition-colors"
                style={
                  active
                    ? { background: "var(--accent-solid)", color: "#fff" }
                    : {
                        background: "var(--bg-surface)",
                        color: "var(--text-secondary)",
                      }
                }
              >
                {opt.label}
              </button>
            );
          })}
        </div>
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
        <span>{t(lang, "set.directPlay")}</span>
        <input
          type="checkbox"
          checked={draft.direct_play ?? true}
          onChange={(e) => setDraft({ ...draft, direct_play: e.target.checked })}
          className="accent-[#FF6B4A] w-4 h-4"
        />
      </label>
      <label className="sm:col-span-2 flex items-center justify-between text-xs font-semibold cursor-pointer pt-1 border-t" style={{ borderColor: "var(--border-subtle)" }}>
        <span>{t(lang, "set.mangoAutoUpdate")}</span>
        <input
          type="checkbox"
          checked={draft.mango_auto_update ?? true}
          onChange={(e) =>
            setDraft({ ...draft, mango_auto_update: e.target.checked })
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
      <label className="sm:col-span-2 flex items-center justify-between gap-3 text-xs font-semibold cursor-pointer pt-1 border-t" style={{ borderColor: "var(--border-subtle)" }}>
        <span className="flex items-center gap-2 min-w-0">
          <WifiOff className="w-3.5 h-3.5 shrink-0 text-[var(--warning)]" />
          <span>
            <span className="block">{t(lang, "set.offlineMode")}</span>
            <span className="block text-[11px] font-normal" style={{ color: "var(--text-muted)" }}>
              {t(lang, "set.offlineModeDesc")}
            </span>
          </span>
        </span>
        <input
          type="checkbox"
          data-settings-offline-mode="true"
          checked={Boolean(draft.offline_mode)}
          onChange={(e) => {
            sounds.tick();
            setDraft({ ...draft, offline_mode: e.target.checked });
          }}
          className="accent-[#FF6B4A] w-4 h-4 shrink-0"
        />
      </label>
      {LINUX && (
        <div
          className="sm:col-span-2 pt-2 border-t space-y-2"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <label className="flex items-center justify-between text-xs font-semibold cursor-pointer">
            <span>{t(lang, "set.useProton")}</span>
            <input
              type="checkbox"
              checked={draft.use_proton ?? true}
              onChange={(e) =>
                setDraft({ ...draft, use_proton: e.target.checked })
              }
              className="accent-[#FF6B4A] w-4 h-4"
            />
          </label>
          {linuxEnv && (
            <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
              <span>
                {linuxEnv.protons.length > 0
                  ? t(lang, "set.protonDetected", {
                      name: draft.proton_path || linuxEnv.protons[0].name,
                      count: linuxEnv.protons.length,
                    })
                  : t(lang, "set.protonNone")}
              </span>
              {linuxEnv.in_gamescope && (
                <span
                  className="px-2 py-0.5 rounded-full font-bold"
                  style={{ background: "rgba(34,197,94,0.14)", color: "var(--success)" }}
                >
                  Gamescope · Steam Deck
                </span>
              )}
            </div>
          )}
          {linuxEnv && linuxEnv.protons.length > 1 && (draft.use_proton ?? true) && (
            <div className="flex flex-wrap gap-1.5 pt-1">
              <button
                type="button"
                onClick={() => setDraft({ ...draft, proton_path: null })}
                className="px-2.5 py-1 rounded-xl text-[11px] font-semibold cursor-pointer"
                style={
                  !draft.proton_path
                    ? { background: "var(--accent-solid)", color: "#fff" }
                    : { background: "var(--bg-surface)", color: "var(--text-secondary)" }
                }
              >
                Auto
              </button>
              {linuxEnv.protons.slice(0, 6).map((rt) => (
                <button
                  key={rt.proton_script}
                  type="button"
                  onClick={() => setDraft({ ...draft, proton_path: rt.name })}
                  className="px-2.5 py-1 rounded-xl text-[11px] font-semibold cursor-pointer"
                  style={
                    draft.proton_path === rt.name
                      ? { background: "var(--accent-solid)", color: "#fff" }
                      : { background: "var(--bg-surface)", color: "var(--text-secondary)" }
                  }
                >
                  {rt.name}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
    </div>

    <div
      className="sm:col-span-2 rounded-2xl p-4 flex flex-wrap items-center justify-between gap-3"
      style={{
        background: "var(--bg-canvas)",
        border: "1px solid var(--border-subtle)",
      }}
    >
      <div className="space-y-0.5 min-w-0">
        <div className="text-xs font-bold flex items-center gap-1.5">
          <MonitorUp className="w-4 h-4 text-[var(--violet)]" />
          <span>{t(lang, "set.steamTitle")}</span>
        </div>
        <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          {t(lang, "set.steamDesc")}
        </div>
      </div>
      <button
        type="button"
        disabled={addingSteam}
        data-settings-add-steam="true"
        onClick={async () => {
          sounds.confirm();
          setAddingSteam(true);
          try {
            const res = await api.addMangoToSteam();
            const key = res.updated_profiles > 1 ? "toast.addedToSteamMany" : "toast.addedToSteam";
            onToast?.(t(lang, key, { count: res.updated_profiles }));
          } catch (e) {
            onToast?.(formatBackendError(lang, e));
          } finally {
            setAddingSteam(false);
          }
        }}
        className="px-3.5 py-2 rounded-xl text-xs font-bold cursor-pointer transition-all disabled:opacity-50 shrink-0"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
          color: "var(--text-primary)",
        }}
      >
        {t(lang, "set.addToSteam")}
      </button>
    </div>

    <div
      className="sm:col-span-2 rounded-2xl p-4 space-y-2.5"
      style={{
        background: "var(--bg-canvas)",
        border: "1px solid var(--border-subtle)",
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="space-y-0.5 min-w-0">
          <div className="text-xs font-bold flex items-center gap-1.5">
            <Cloud className="w-4 h-4 text-[var(--info)]" />
            <span>{t(lang, "set.saveSyncTitle")}</span>
          </div>
          <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            {t(lang, "set.saveSyncDesc")}
          </div>
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            data-settings-pick-sync="true"
            onClick={async () => {
              sounds.tick();
              const dir = await api.pickFolder(t(lang, "set.saveSyncPick"));
              if (dir) setDraft({ ...draft, save_sync_dir: dir });
            }}
            className="px-3 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-strong)",
              color: "var(--text-primary)",
            }}
          >
            <FolderOpen className="w-3.5 h-3.5" />
            <span>{t(lang, "set.saveSyncChoose")}</span>
          </button>
          {draft.save_sync_dir && (
            <button
              type="button"
              onClick={() => {
                sounds.back();
                setDraft({ ...draft, save_sync_dir: null, save_sync_auto: false });
              }}
              aria-label={t(lang, "common.close")}
              className="p-1.5 rounded-xl cursor-pointer hover:bg-[var(--hover-bg)]"
              style={{ color: "var(--text-muted)" }}
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>
      </div>
      <div
        className="text-[11px] font-mono truncate px-3 py-1.5 rounded-xl"
        style={{
          background: "var(--bg-surface)",
          color: draft.save_sync_dir ? "var(--text-primary)" : "var(--text-muted)",
        }}
      >
        {draft.save_sync_dir || t(lang, "set.saveSyncNone")}
      </div>
      {draft.save_sync_dir && (
        <label className="flex items-center justify-between text-xs font-semibold cursor-pointer pt-1">
          <span>{t(lang, "set.saveSyncAuto")}</span>
          <input
            type="checkbox"
            checked={Boolean(draft.save_sync_auto)}
            onChange={(e) =>
              setDraft({ ...draft, save_sync_auto: e.target.checked })
            }
            className="accent-[#FF6B4A] w-4 h-4"
          />
        </label>
      )}
    </div>

    <div
      className="sm:col-span-2 rounded-2xl p-4 flex flex-wrap items-center justify-between gap-3"
      style={{
        background: "var(--bg-canvas)",
        border: "1px solid var(--border-subtle)",
      }}
    >
      <div className="space-y-0.5 min-w-0 flex-1">
        <div className="text-xs font-bold flex items-center gap-1.5">
          <Package className="w-4 h-4 text-[var(--success)]" />
          <span>{t(lang, "set.profileTitle")}</span>
        </div>
        <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          {t(lang, "set.profileDesc")}
        </div>
      </div>
      <div className="flex items-center gap-2 shrink-0">
        <button
          type="button"
          disabled={profileBusy}
          data-settings-export-profile="true"
          onClick={async () => {
            sounds.tick();
            const dest = await api.pickSaveFile(
              t(lang, "set.profileExportPick"),
              "mango-profile.zip",
              ["zip"]
            );
            if (!dest) return;
            setProfileBusy(true);
            try {
              if (onBeforeExport) {
                const flushed = await onBeforeExport();
                if (!flushed) return;
              }
              const res = await api.exportProfile(dest);
              sounds.confirm();
              const sent = t(lang, "toast.profileExported", {
                games: res.games_count,
                collections: res.collections_count,
              });
              const left = t(lang, "toast.profileLeft", { count: res.artworks_left });
              onToast?.(res.artworks_left > 0 ? `${sent} ${left}` : sent);
            } catch (e) {
              onToast?.(formatBackendError(lang, e));
            } finally {
              setProfileBusy(false);
            }
          }}
          className="px-3 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-strong)",
            color: "var(--text-primary)",
          }}
        >
          <Download className="w-3.5 h-3.5" />
          <span>{t(lang, "set.profileExport")}</span>
        </button>
        <button
          type="button"
          disabled={profileBusy}
          data-settings-import-profile="true"
          onClick={async () => {
            sounds.tick();
            const src = await api.pickFile(t(lang, "set.profileImportPick"), ["zip"]);
            if (!src) return;
            setProfileBusy(true);
            try {
              // What was changed in this window is kept first, as before an export: the imported
              // settings take the place of the draft, a folder just added went with it
              if (onBeforeExport) {
                const flushed = await onBeforeExport();
                if (!flushed) return;
              }
              const res = await api.importProfile(src);
              sounds.confirm();
              onProfileImported?.(res);
              const got = t(lang, "toast.profileImported", {
                games: res.matched_games,
                collections: res.collections_count,
              });
              onToast?.(res.whole ? got : `${got} ${t(lang, "toast.profilePart")}`);
            } catch (e) {
              onToast?.(formatBackendError(lang, e));
            } finally {
              setProfileBusy(false);
            }
          }}
          className="px-3 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-strong)",
            color: "var(--text-primary)",
          }}
        >
          <Upload className="w-3.5 h-3.5" />
          <span>{t(lang, "set.profileImport")}</span>
        </button>
      </div>
    </div>
  </section>
  );
};
