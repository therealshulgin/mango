import React from "react";
import { t, type Lang, type TranslationKey } from "../lib/i18n";
import { sounds } from "../lib/sounds";

/** Recomps, emulated games, or both, on a console Mango emulates. */
export type GameKind = "all" | "recomp" | "emulated";

const KINDS: { kind: GameKind; label: TranslationKey }[] = [
  { kind: "all", label: "lib.kindAll" },
  { kind: "recomp", label: "lib.kindRecomp" },
  { kind: "emulated", label: "lib.kindEmulated" },
];

interface KindFilterProps {
  lang: Lang;
  value: GameKind;
  onChange: (value: GameKind) => void;
  counts: Record<GameKind, number>;
}

/** Quieter segmented control under the platform one: "All / Recomp / Emulation". */
export const KindFilter: React.FC<KindFilterProps> = ({ lang, value, onChange, counts }) => (
  <div
    className="flex p-0.5 rounded-full gap-0.5"
    style={{
      background: "var(--bg-surface)",
      border: "1px solid var(--border-subtle)",
    }}
  >
    {KINDS.map(({ kind, label }) => {
      const active = value === kind;
      return (
        <button
          key={kind}
          type="button"
          onClick={() => {
            sounds.tick();
            onChange(kind);
          }}
          aria-pressed={active}
          className="px-3 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all flex items-center gap-1.5"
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
          <span>{t(lang, label)}</span>
          <span
            className="tabular-nums text-[10px]"
            style={{ opacity: active ? 0.85 : 0.6 }}
          >
            {counts[kind]}
          </span>
        </button>
      );
    })}
  </div>
);
