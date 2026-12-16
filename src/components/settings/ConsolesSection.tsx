import React from "react";
import { t, type Lang } from "../../lib/i18n";
import {
  EMULATED_PLATFORMS,
  EMULATION_ENGINES,
  PLATFORMS,
  PLATFORM_TITLES,
  recompConsoles,
  withConsole,
} from "../../lib/platforms";
import type { MangoConfig } from "../../types/mango";
import { ExperimentalPill } from "../ConsoleMark";

interface ConsolesSectionProps {
  lang: Lang;
  draft: MangoConfig;
  setDraft: React.Dispatch<React.SetStateAction<MangoConfig>>;
}

/** The consoles Mango shows: their recomps, and the ROMs it plays for those it emulates. */
export const ConsolesSection: React.FC<ConsolesSectionProps> = ({ lang, draft, setDraft }) => {
  const recomps = recompConsoles(draft);
  const set = (change: Partial<MangoConfig>) => setDraft({ ...draft, ...change });
  return (
    <section className="space-y-2.5">
      <div>
        <h3 className="text-sm font-bold">{t(lang, "set.consolesTitle")}</h3>
        <p className="text-xs" style={{ color: "var(--text-muted)" }}>
          {t(lang, "set.consolesDesc")}
        </p>
      </div>
      <div
        className="rounded-2xl divide-y"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
          borderColor: "var(--border-subtle)",
        }}
      >
        {PLATFORMS.map((console) => {
          const emulates = (EMULATED_PLATFORMS as string[]).includes(console);
          return (
            <div
              key={console}
              className="flex flex-wrap items-center justify-between gap-x-5 gap-y-1.5 px-4 py-2.5"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <span className="flex items-center gap-2 text-xs font-bold">
                {PLATFORM_TITLES[console]}
                <ExperimentalPill lang={lang} platform={console} />
              </span>
              <div className="flex items-center gap-5">
                {emulates && (
                  <label
                    className="flex items-center gap-2 text-xs font-semibold cursor-pointer"
                    title={t(lang, "set.emulationDesc", { engine: EMULATION_ENGINES[console] ?? "" })}
                  >
                    <span>{t(lang, "set.consoleEmulation")}</span>
                    <ExperimentalPill lang={lang} platform={console} emulation />
                    <input
                      type="checkbox"
                      checked={draft.emulated_consoles.includes(console)}
                      onChange={(e) =>
                        set({
                          emulated_consoles: withConsole(draft.emulated_consoles, console, e.target.checked),
                        })
                      }
                      className="accent-[#FF6B4A] w-4 h-4"
                    />
                  </label>
                )}
                <label className="flex items-center gap-2 text-xs font-semibold cursor-pointer">
                  <span>{t(lang, "set.consoleRecomps")}</span>
                  <input
                    type="checkbox"
                    checked={recomps.includes(console)}
                    onChange={(e) =>
                      set({ recomp_consoles: withConsole(recomps, console, e.target.checked) })
                    }
                    className="accent-[#FF6B4A] w-4 h-4"
                  />
                </label>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
};
