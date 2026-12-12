import React from "react";
import { FolderPlus, Loader2, Radar, Trash2 } from "lucide-react";
import { isWithin } from "../../lib/api";
import { t, tCount, type Lang } from "../../lib/i18n";
import { exampleFolder } from "../../lib/system";
import type { DiscoveredFolder, GameEntry, MangoConfig } from "../../types/mango";

interface ScanDirsSectionProps {
  lang: Lang;
  draft: MangoConfig;
  library: GameEntry[];
  discovering: boolean;
  discovered: DiscoveredFolder[] | null;
  onDiscoverDrives: () => void;
  onAddScanDir: () => void;
  onAddDiscovered: (folderPath: string) => void;
  onRemoveScanDir: (dir: string) => void;
  onRestoreRemoved: () => void;
}

/**
 * The scanned folders, with the number of games in each, the search for recomp folders across
 * every drive, and the games taken out of the library, to put back.
 */
export const ScanDirsSection: React.FC<ScanDirsSectionProps> = ({
  lang,
  draft,
  library,
  discovering,
  discovered,
  onDiscoverDrives: handleDiscoverDrives,
  onAddScanDir: handleAddScanDir,
  onAddDiscovered: handleAddDiscovered,
  onRemoveScanDir: handleRemoveScanDir,
  onRestoreRemoved,
}) => {
  const removedCount = library.filter((g) => g.hidden).length;
  const countGamesInDir = (dir: string) =>
    library.filter((g) => !g.hidden && isWithin(g.install_dir, dir)).length;

  return (
    <section className="space-y-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 className="text-sm font-bold">
            {t(lang, "set.scanDirsTitle")}
          </h3>
          <p className="text-xs" style={{ color: "var(--text-muted)" }}>
            {t(lang, "set.scanDirsDesc")}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={handleDiscoverDrives}
            disabled={discovering}
            className="px-3 py-1.5 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-strong)",
              color: "var(--text-primary)",
            }}
          >
            {discovering ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--info)]" />
            ) : (
              <Radar className="w-3.5 h-3.5 text-[var(--info)]" />
            )}
            <span>
              {discovering
                ? t(lang, "set.discovering")
                : t(lang, "set.discoverDrives")}
            </span>
          </button>
          <button
            onClick={handleAddScanDir}
            className="px-3.5 py-1.5 rounded-full text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer"
            style={{ background: "var(--accent-solid)" }}
          >
            <FolderPlus className="w-3.5 h-3.5" />
            <span>{t(lang, "set.addDir")}</span>
          </button>
        </div>
      </div>

      {discovered && (
        <div
          className="rounded-2xl p-3 space-y-2"
          style={{
            background: "rgba(56, 189, 248, 0.08)",
            border: "1px solid rgba(56, 189, 248, 0.25)",
          }}
        >
          <div className="text-xs font-bold text-[var(--info)]">
            {discovered.length > 0
              ? t(lang, "set.discoveredTitle")
              : t(lang, "set.discoveredNone")}
          </div>
          {discovered.map((f) => {
            const isAdded = draft.scan_dirs.some(
              (d) => d.toLowerCase() === f.path.toLowerCase()
            );
            return (
              <div
                key={f.path}
                className="flex items-center justify-between gap-2 px-3 py-2 rounded-xl"
                style={{ background: "var(--bg-canvas)" }}
              >
                <div className="min-w-0">
                  <div className="text-xs font-mono truncate select-text">
                    {f.path}
                  </div>
                  <div
                    className="text-[10px] truncate"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {t(lang, "set.gamesInDir", { count: f.game_count })} ·{" "}
                    {f.sample_games.join(", ")}
                  </div>
                </div>
                <button
                  type="button"
                  disabled={isAdded}
                  onClick={() => handleAddDiscovered(f.path)}
                  className="px-3 py-1 rounded-full text-[11px] font-bold cursor-pointer shrink-0 disabled:opacity-50"
                  style={
                    isAdded
                      ? {
                          background: "rgba(34,197,94,0.15)",
                          color: "var(--success)",
                        }
                      : {
                          background: "var(--accent-solid)",
                          color: "#fff",
                        }
                  }
                >
                  {isAdded
                    ? t(lang, "set.alreadyAdded")
                    : t(lang, "set.add")}
                </button>
              </div>
            );
          })}
        </div>
      )}

      <div className="space-y-2">
        {draft.scan_dirs.length === 0 && (
          <div
            className="rounded-2xl p-4 text-xs text-center"
            style={{
              background: "var(--bg-canvas)",
              color: "var(--text-muted)",
            }}
          >
            {t(lang, "set.noDirs")} <code>{exampleFolder("Games/Recomps")}</code>.
          </div>
        )}
        {draft.scan_dirs.map((dir) => {
          const count = countGamesInDir(dir);
          return (
            <div
              key={dir}
              className="flex items-center justify-between gap-3 px-4 py-2.5 rounded-2xl"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="flex items-center gap-2 min-w-0">
                <span className="text-xs font-mono truncate select-text">
                  {dir}
                </span>
                <span
                  className="px-2 py-0.5 rounded-full text-[10px] font-semibold shrink-0"
                  style={{
                    background: "var(--bg-surface)",
                    color: "var(--text-muted)",
                  }}
                >
                  {t(lang, "set.gamesInDir", { count })}
                </span>
              </div>
              <button
                type="button"
                onClick={() => handleRemoveScanDir(dir)}
                title={t(lang, "drawer.removeBtn")}
                aria-label={t(lang, "drawer.removeBtn")}
                className="p-1.5 rounded-xl text-[var(--danger)] hover:bg-red-500/15 cursor-pointer"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          );
        })}
        {removedCount > 0 && (
          <div
            className="flex items-center justify-between gap-3 px-4 py-2.5 rounded-2xl text-xs"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <span style={{ color: "var(--text-muted)" }}>
              {tCount(lang, "set.removedGames", removedCount)}
            </span>
            <button
              type="button"
              onClick={onRestoreRemoved}
              className="px-3 py-1 rounded-full text-[11px] font-bold cursor-pointer shrink-0 hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-strong)",
              }}
            >
              {t(lang, "set.restoreRemoved")}
            </button>
          </div>
        )}
      </div>
    </section>
  );
};
