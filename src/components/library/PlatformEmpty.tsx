import React from "react";
import { type MainTab } from "../TopBar";
import { t, type Lang } from "../../lib/i18n";
import { PLATFORM_TITLES, type PlatformFilterValue } from "../../lib/platforms";
import { sounds } from "../../lib/sounds";

interface PlatformEmptyProps {
  lang: Lang;
  /** Never "all": this view is for one console without any game. */
  libraryPlatform: Exclude<PlatformFilterValue, "all">;
  /** Its recomps show in the catalog. */
  inCatalog: boolean;
  /** Its games are emulated: they come from the dump folders. */
  emulated: boolean;
  setCatalogPlatform: React.Dispatch<React.SetStateAction<PlatformFilterValue>>;
  setActiveTab: React.Dispatch<React.SetStateAction<MainTab>>;
  onOpenSettings: () => void;
}

export const PlatformEmpty: React.FC<PlatformEmptyProps> = ({
  lang,
  libraryPlatform,
  inCatalog,
  emulated,
  setCatalogPlatform,
  setActiveTab,
  onOpenSettings,
}) => (
  <main
    data-nav-menu="page"
    className="flex-1 flex flex-col items-center justify-center p-8 text-center gap-4"
  >
    <div className="space-y-1 max-w-md">
      <h2 className="text-xl font-extrabold">
        {t(lang, "lib.platformEmptyTitle", {
          platform: PLATFORM_TITLES[libraryPlatform],
        })}
      </h2>
      <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
        {t(lang, emulated ? "lib.platformEmptyDumps" : "lib.platformEmptyDesc")}
      </p>
    </div>
    <div className="flex flex-wrap items-center justify-center gap-2.5 mt-2">
      {emulated && (
        <button
          type="button"
          onClick={onOpenSettings}
          className="px-5 py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer"
          style={{ background: "var(--accent-gradient)" }}
        >
          {t(lang, "lib.openDumpDirs")}
        </button>
      )}
      {inCatalog && (
        <button
          type="button"
          onClick={() => {
            sounds.confirm();
            setCatalogPlatform(libraryPlatform);
            setActiveTab("catalog");
          }}
          className={`px-5 py-2.5 rounded-2xl text-sm font-bold cursor-pointer ${emulated ? "" : "text-white"}`}
          style={
            emulated
              ? { background: "var(--bg-surface)", border: "1px solid var(--border-subtle)" }
              : { background: "var(--accent-gradient)" }
          }
        >
          {t(lang, "lib.openPlatformCatalog", {
            platform: PLATFORM_TITLES[libraryPlatform],
          })}
        </button>
      )}
    </div>
  </main>
);
