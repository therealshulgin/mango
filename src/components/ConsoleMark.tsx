import React from "react";
import { t, type Lang } from "../lib/i18n";
import { isExperimental, isExperimentalEmulation, type Platform } from "../lib/platforms";

/** The colours of a console's own logo or buttons, and their shape. */
const MARKS: Partial<Record<Platform, { shape: string; colors: string[] }>> = {
  // The four colors of the Nintendo 64 logo
  N64: { shape: "rounded-[3px]", colors: ["#E4000F", "#00953A", "#0050B5", "#FFC20E"] },
  // The four buttons of the Super Famicom controller: A, B, X, Y
  SNES: { shape: "rounded-full", colors: ["#D7202F", "#F5C200", "#1C5FB0", "#16944A"] },
  // The NES controller: its grey, and its two red buttons
  NES: { shape: "rounded-[2px]", colors: ["#A6A6A6", "#D7202F", "#B71C1C"] },
  // The GameCube controller's: A, B, the C stick and Z
  GameCube: { shape: "rounded-full", colors: ["#00A57C", "#D7202F", "#F5C200", "#5B52B5"] },
  // The Wii's light bar & crisp cyan
  Wii: { shape: "rounded-full", colors: ["#00A9E0", "#9ADDF5"] },
  // The Wii U's two screens, the TV and the GamePad, in the blue of its logo
  "Wii U": { shape: "rounded-[3px]", colors: ["#009AC7", "#7FCDE3"] },
};

/** What comes before a console's name at the head of its part of the catalog. */
export const ConsoleMark: React.FC<{ platform: Platform }> = ({ platform }) => {
  const mark = MARKS[platform];
  if (!mark) {
    return (
      <span
        className="w-1.5 h-5 rounded-full"
        style={{ background: "var(--accent-solid)" }}
        aria-hidden="true"
      />
    );
  }
  return (
    <span className="flex gap-0.5" aria-hidden="true">
      {mark.colors.map((c) => (
        <span key={c} className={`w-2 h-2 ${mark.shape}`} style={{ background: c }} />
      ))}
    </span>
  );
};

/** "Experimental", beside the name of a console that is, or of its emulation when only that is. */
export const ExperimentalPill: React.FC<{ lang: Lang; platform: string; emulation?: boolean }> = ({
  lang,
  platform,
  emulation = false,
}) =>
  (emulation ? isExperimentalEmulation(platform) && !isExperimental(platform) : isExperimental(platform)) ? (
    <span
      className="px-2 py-0.5 rounded-full text-[10px] font-bold shrink-0"
      style={{
        background: "var(--bg-surface-hover)",
        border: "1px solid var(--border-strong)",
        color: "var(--text-secondary)",
      }}
    >
      {t(lang, "console.experimental")}
    </span>
  ) : null;
