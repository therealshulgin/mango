import React from "react";
import { t, type Lang } from "../lib/i18n";
import type { Platform, PlatformFilterValue } from "../lib/platforms";
import { sounds } from "../lib/sounds";

interface PlatformFilterProps {
  lang: Lang;
  value: PlatformFilterValue;
  onChange: (value: PlatformFilterValue) => void;
  /** The consoles the settings show. */
  platforms: readonly Platform[];
  /** Shown next to each label when given. */
  counts?: Record<PlatformFilterValue, number>;
}

/** Segmented "All / Switch 2 / Switch / N64 / SNES" control shared by the library and the catalog. */
export const PlatformFilter: React.FC<PlatformFilterProps> = ({
  lang,
  value,
  onChange,
  platforms,
  counts,
}) => (
  <div
    className="flex p-1 rounded-full gap-1"
    style={{
      background: "var(--bg-surface)",
      border: "1px solid var(--border-subtle)",
    }}
  >
    {(["all", ...platforms] as PlatformFilterValue[]).map((pf) => {
      const active = value === pf;
      return (
        <button
          key={pf}
          type="button"
          onClick={() => {
            sounds.tick();
            onChange(pf);
          }}
          aria-pressed={active}
          className="px-3.5 py-1 rounded-full text-xs font-bold cursor-pointer transition-all flex items-center gap-1.5"
          style={
            active
              ? { background: "var(--accent-solid)", color: "#fff" }
              : { color: "var(--text-secondary)" }
          }
        >
          <span>{pf === "all" ? t(lang, "cat.all") : pf}</span>
          {counts && (
            <span
              className="tabular-nums text-[10px]"
              style={{ opacity: active ? 0.85 : 0.6 }}
            >
              {counts[pf]}
            </span>
          )}
        </button>
      );
    })}
  </div>
);
