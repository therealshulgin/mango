import React from "react";
import { t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";

export type DrawerTab = "overview" | "ini" | "mods" | "saves" | "diag" | "paths";

export function visibleDrawerTabs(
  emulated: boolean,
  hasMods: boolean,
  hasLogs: boolean
): DrawerTab[] {
  const all: DrawerTab[] = ["overview", "ini", "mods", "saves", "diag", "paths"];
  return all.filter((id) => {
    if (!emulated) return true;
    if (id === "overview" || id === "ini" || id === "saves" || id === "paths") return true;
    if (id === "mods") return hasMods;
    if (id === "diag") return hasLogs;
    return false;
  });
}

interface DrawerTabsProps {
  lang: Lang;
  emulated: boolean;
  hasMods?: boolean;
  hasLogs?: boolean;
  /** True when the mods tab represents Wii U Cemu Graphic Packs. */
  isCemuPacks?: boolean;
  tab: DrawerTab;
  setTab: React.Dispatch<React.SetStateAction<DrawerTab>>;
}

/** The game sheet's tabs: emulated games expose per-game emulator options, plus mods/logs when present. */
export const DrawerTabs: React.FC<DrawerTabsProps> = ({
  lang,
  emulated,
  hasMods = false,
  hasLogs = false,
  isCemuPacks = false,
  tab,
  setTab,
}) => {
  const allowed = new Set(visibleDrawerTabs(emulated, hasMods, hasLogs));
  const labels: Record<DrawerTab, string> = {
    overview: t(lang, "drawer.tabOverview"),
    ini: t(lang, emulated ? "drawer.tabOptions" : "drawer.tabIni"),
    mods: t(lang, isCemuPacks ? "drawer.tabGraphicPacks" : "drawer.tabMods"),
    saves: t(lang, "drawer.tabSaves"),
    diag: t(lang, "drawer.tabDiag"),
    paths: t(lang, "drawer.tabAdvanced"),
  };
  return (
    <div className="flex flex-wrap gap-1 mt-4">
      {(["overview", "ini", "mods", "saves", "diag", "paths"] as DrawerTab[])
        .filter((id) => allowed.has(id))
        .map((id) => (
          <button
            key={id}
            type="button"
            data-drawer-tab={id}
            // A tab opened from its overview's shortcuts starts here, not at the shortcut's rank
            data-nav-start={tab === id ? "true" : undefined}
            onClick={() => {
              sounds.tick();
              setTab(id);
            }}
            className="px-3 py-1.5 rounded-full text-xs font-bold transition-all cursor-pointer"
            style={
              tab === id
                ? { background: "var(--text-primary)", color: "var(--bg-canvas)" }
                : { color: "var(--text-secondary)" }
            }
          >
            {labels[id]}
          </button>
        ))}
    </div>
  );
};
