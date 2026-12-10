import React from "react";
import { t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";

export type DrawerTab = "overview" | "ini" | "mods" | "saves" | "diag" | "paths";

interface DrawerTabsProps {
  lang: Lang;
  emulated: boolean;
  tab: DrawerTab;
  setTab: React.Dispatch<React.SetStateAction<DrawerTab>>;
}

/** The game sheet's tabs: an emulated game has no .ini, mods or logs tab. */
export const DrawerTabs: React.FC<DrawerTabsProps> = ({
  lang,
  emulated,
  tab,
  setTab,
}) => (
  <div className="flex flex-wrap gap-1 mt-4">
    {[
      { id: "overview", label: t(lang, "drawer.tabOverview") },
      { id: "ini", label: t(lang, "drawer.tabIni") },
      { id: "mods", label: t(lang, "drawer.tabMods") },
      { id: "saves", label: t(lang, "drawer.tabSaves") },
      { id: "diag", label: t(lang, "drawer.tabDiag") },
      { id: "paths", label: t(lang, "drawer.tabAdvanced") },
    ]
      // An emulated game has no .ini, mods or logs of its own
      .filter((tb) => !emulated || ["overview", "saves", "paths"].includes(tb.id))
      .map((tb) => (
      <button
        key={tb.id}
        onClick={() => {
          sounds.tick();
          setTab(
            tb.id as
              | "overview"
              | "ini"
              | "mods"
              | "saves"
              | "diag"
              | "paths"
          );
        }}
        className="px-3 py-1.5 rounded-full text-xs font-bold transition-all cursor-pointer"
        style={
          tab === tb.id
            ? { background: "var(--text-primary)", color: "var(--bg-canvas)" }
            : { color: "var(--text-secondary)" }
        }
      >
        {tb.label}
      </button>
    ))}
  </div>
);
