import React from "react";
import { Gamepad2, Globe } from "lucide-react";
import { confirmsOnRight } from "../../lib/gamepad";
import { t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import type { MangoConfig } from "../../types/mango";

interface PreferencesSectionProps {
  lang: Lang;
  draft: MangoConfig;
  setDraft: React.Dispatch<React.SetStateAction<MangoConfig>>;
}

/** Interface language, controller layout, and the sound, launch and library switches. */
export const PreferencesSection: React.FC<PreferencesSectionProps> = ({
  lang,
  draft,
  setDraft,
}) => (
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
    </div>
  </section>
);
