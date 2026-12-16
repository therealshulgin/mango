import React from "react";
import { Loader2 } from "lucide-react";
import mangoLogo from "../../assets/mango-logo.png";
import { type SettingsTab } from "../SettingsModal";
import { type MainTab } from "../TopBar";
import { t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";

interface EmptyLibraryProps {
  search: string;
  favoritesOnly?: boolean;
  collectionFiltered?: boolean;
  statusFiltered?: boolean;
  onClearFilters?: () => void;
  /** The disks are being read: the games may be on their way. */
  scanning: boolean;
  lang: Lang;
  setSettingsTab: React.Dispatch<React.SetStateAction<SettingsTab>>;
  setSettingsOpen: React.Dispatch<React.SetStateAction<boolean>>;
  setActiveTab: React.Dispatch<React.SetStateAction<MainTab>>;
}

export const EmptyLibrary: React.FC<EmptyLibraryProps> = ({
  search,
  favoritesOnly = false,
  collectionFiltered = false,
  statusFiltered = false,
  onClearFilters,
  scanning,
  lang,
  setSettingsTab,
  setSettingsOpen,
  setActiveTab,
}) => (
  <main
    data-nav-menu="page"
    className="flex-1 flex flex-col items-center justify-center p-8 text-center gap-4"
  >
    <img
      src={mangoLogo}
      alt="Mango"
      draggable={false}
      className="w-20 h-20 object-contain drop-shadow-2xl select-none"
    />
    {scanning && !search && !favoritesOnly && !collectionFiltered && !statusFiltered ? (
      <div
        role="status"
        className="flex items-center gap-2.5 text-sm font-semibold"
        style={{ color: "var(--text-secondary)" }}
      >
        <Loader2 className="w-4 h-4 animate-spin text-[var(--info)]" />
        {t(lang, "home.scanning")}
      </div>
    ) : (favoritesOnly || collectionFiltered || statusFiltered) && !search ? (
      <>
        <div className="space-y-1 max-w-md">
          <h2 className="text-xl font-extrabold">
            {t(
              lang,
              favoritesOnly
                ? "home.emptyFavoritesTitle"
                : statusFiltered
                  ? "status.emptyTitle"
                  : "col.emptyCollectionTitle"
            )}
          </h2>
          <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
            {t(
              lang,
              favoritesOnly
                ? "home.emptyFavoritesDesc"
                : statusFiltered
                  ? "status.emptyDesc"
                  : "col.emptyCollectionDesc"
            )}
          </p>
        </div>
        {onClearFilters && (
          <div className="flex gap-3 mt-2">
            <button
              type="button"
              onClick={() => {
                sounds.confirm();
                onClearFilters();
              }}
              className="px-5 py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer"
              style={{
                background: "var(--accent-gradient)",
              }}
            >
              {t(lang, "home.showAllGames")}
            </button>
          </div>
        )}
      </>
    ) : (
      <>
        <div className="space-y-1 max-w-md">
          <h2 className="text-xl font-extrabold">
            {search
              ? t(lang, "home.emptySearchTitle")
              : t(lang, "home.emptyTitle")}
          </h2>
          <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
            {search
              ? t(lang, "home.emptySearchDesc")
              : t(lang, "home.emptyDesc")}
          </p>
        </div>
        <div className="flex gap-3 mt-2">
          <button
            type="button"
            onClick={() => {
              sounds.confirm();
              setSettingsTab("general");
              setSettingsOpen(true);
            }}
            className="px-5 py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer"
            style={{
              background: "var(--accent-gradient)",
            }}
          >
            {t(lang, "home.configureFolders")}
          </button>
          <button
            type="button"
            onClick={() => setActiveTab("catalog")}
            className="px-5 py-2.5 rounded-2xl text-sm font-bold cursor-pointer"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-strong)",
            }}
          >
            {t(lang, "home.openCatalog")}
          </button>
        </div>
      </>
    )}
  </main>
);
