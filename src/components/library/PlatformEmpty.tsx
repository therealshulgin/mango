import React from "react";
import { Loader2, Search } from "lucide-react";
import { type MainTab } from "../TopBar";
import { dumpsOf } from "../../lib/dumps";
import { t, type Lang, type TranslationKey } from "../../lib/i18n";
import { PLATFORM_TITLES, type PlatformFilterValue } from "../../lib/platforms";
import { sounds } from "../../lib/sounds";
import { ChoiceRow } from "../setup/ChoiceRow";
import { useDiskSearch } from "./useDiskSearch";

interface PlatformEmptyProps {
  lang: Lang;
  /** Never "all": this view is for one console without any game. */
  libraryPlatform: Exclude<PlatformFilterValue, "all">;
  /** Its recomps show in the catalog. */
  inCatalog: boolean;
  /** Its games are emulated: they come from the dump folders. */
  emulated: boolean;
  dumpDirs: string[];
  /** Keeps these folders as dump folders: their games join the library. */
  onAddDumpDirs: (dirs: string[]) => void;
  setCatalogPlatform: React.Dispatch<React.SetStateAction<PlatformFilterValue>>;
  setActiveTab: React.Dispatch<React.SetStateAction<MainTab>>;
  onOpenSettings: () => void;
}

const BUTTON = "px-5 py-2.5 rounded-2xl text-sm font-bold cursor-pointer";
const MAIN = { background: "var(--accent-gradient)" };
const OTHER = { background: "var(--bg-surface)", border: "1px solid var(--border-subtle)" };

export const PlatformEmpty: React.FC<PlatformEmptyProps> = ({
  lang,
  libraryPlatform,
  inCatalog,
  emulated,
  dumpDirs,
  onAddDumpDirs,
  setCatalogPlatform,
  setActiveTab,
  onOpenSettings,
}) => {
  const platform = PLATFORM_TITLES[libraryPlatform];
  const { state, search, rows, kept, toggle } = useDiskSearch(libraryPlatform, dumpDirs);
  const searching = state === "searching";
  const waits = searching || (rows.length > 0 && kept.length === 0);
  const said: TranslationKey = !emulated
    ? "lib.platformEmptyDesc"
    : state === "over"
      ? rows.length > 0
        ? "lib.foundOnDisks"
        : "lib.noneOnDisks"
      : "lib.platformEmptyDumps";

  return (
    <main
      data-nav-menu="page"
      className="flex-1 min-h-0 overflow-y-auto flex flex-col items-center p-8 text-center"
    >
      <div className="my-auto flex flex-col items-center gap-4 w-full">
        <div className="space-y-1 max-w-md" role="status">
          <h2 className="text-xl font-extrabold">{t(lang, "lib.platformEmptyTitle", { platform })}</h2>
          <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
            {t(lang, said, { platform })}
          </p>
        </div>

        {rows.length > 0 && (
          <div className="w-full max-w-xl space-y-2.5">
            {rows.map((r) => (
              <ChoiceRow
                key={r.path}
                title={r.path}
                detail={r.found ? dumpsOf(lang, r.found) : ""}
                on={r.on}
                onToggle={() => {
                  sounds.tick();
                  toggle(r.path);
                }}
              />
            ))}
          </div>
        )}

        {/* Alone on its line, the first one a controller comes to. One button for the search, then for
            what it found: the controller stays on it */}
        {emulated && (
          <button
            type="button"
            // Not "disabled", which would take the controller off it
            aria-disabled={waits}
            onClick={() => {
              if (waits) return;
              sounds.confirm();
              if (rows.length > 0) onAddDumpDirs(kept.map((r) => r.path));
              else void search();
            }}
            className={`${BUTTON} mt-2 text-white flex items-center gap-2 aria-disabled:opacity-60 aria-disabled:cursor-default`}
            style={MAIN}
          >
            {searching ? (
              <Loader2 className="w-4 h-4 animate-spin" />
            ) : (
              rows.length === 0 && <Search className="w-4 h-4" />
            )}
            <span>
              {t(
                lang,
                searching ? "setup.searching" : rows.length > 0 ? "set.add" : "lib.searchDisks"
              )}
            </span>
          </button>
        )}
        <div className="flex flex-wrap items-center justify-center gap-2.5">
          {emulated && (
            <button type="button" onClick={onOpenSettings} className={BUTTON} style={OTHER}>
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
              className={`${BUTTON} ${emulated ? "" : "text-white"}`}
              style={emulated ? OTHER : MAIN}
            >
              {t(lang, "lib.openPlatformCatalog", { platform })}
            </button>
          )}
        </div>
      </div>
    </main>
  );
};
