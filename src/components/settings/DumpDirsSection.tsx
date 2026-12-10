import React from "react";
import { FolderPlus, Trash2 } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import type { MangoConfig } from "../../types/mango";

interface DumpDirsSectionProps {
  lang: Lang;
  draft: MangoConfig;
  setDraft: React.Dispatch<React.SetStateAction<MangoConfig>>;
  onAddDumpDir: () => void;
  onRemoveDumpDir: (dir: string) => void;
}

/**
 * The dump folders searched during preparation, subfolders included, and the option that
 * brings their N64 ROMs into the library as emulated games.
 */
export const DumpDirsSection: React.FC<DumpDirsSectionProps> = ({
  lang,
  draft,
  setDraft,
  onAddDumpDir: handleAddDumpDir,
  onRemoveDumpDir: handleRemoveDumpDir,
}) => (
  <section className="space-y-2.5">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <div className="min-w-0 flex-1">
        <h3 className="text-sm font-bold">
          {t(lang, "set.dumpDirsTitle")}
        </h3>
        <p className="text-xs" style={{ color: "var(--text-muted)" }}>
          {t(lang, "set.dumpDirsDesc")}
        </p>
      </div>
      <button
        type="button"
        onClick={handleAddDumpDir}
        className="px-3.5 py-1.5 rounded-full text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer shrink-0"
        style={{ background: "var(--accent-solid)" }}
      >
        <FolderPlus className="w-3.5 h-3.5" />
        <span>{t(lang, "set.addDir")}</span>
      </button>
    </div>

    <div className="space-y-2">
      {draft.dump_dirs.length === 0 && (
        <div
          className="rounded-2xl p-4 text-xs text-center"
          style={{
            background: "var(--bg-canvas)",
            color: "var(--text-muted)",
          }}
        >
          {t(lang, "set.noDumpDirs")} <code>D:\Dumps</code>.
        </div>
      )}
      {draft.dump_dirs.map((dir) => (
        <div
          key={dir}
          className="flex items-center justify-between gap-3 px-4 py-2.5 rounded-2xl"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <span className="text-xs font-mono truncate select-text">
            {dir}
          </span>
          <button
            type="button"
            onClick={() => handleRemoveDumpDir(dir)}
            title={t(lang, "drawer.removeBtn")}
            aria-label={t(lang, "drawer.removeBtn")}
            className="p-1.5 rounded-xl text-[var(--danger)] hover:bg-red-500/15 cursor-pointer"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        </div>
      ))}
    </div>

    {/* N64 ROMs of these folders in the library, played through the emulator */}
    <label
      className="flex items-center justify-between gap-3 px-4 py-2.5 rounded-2xl text-xs font-semibold cursor-pointer"
      style={{
        background: "var(--bg-canvas)",
        border: "1px solid var(--border-subtle)",
      }}
    >
      <span className="min-w-0">
        <span className="block">{t(lang, "set.n64Emulation")}</span>
        <span
          className="block font-normal"
          style={{ color: "var(--text-muted)" }}
        >
          {t(lang, "set.n64EmulationDesc", { engine: "gopher64" })}
        </span>
      </span>
      <input
        type="checkbox"
        checked={draft.n64_emulation ?? false}
        onChange={(e) =>
          setDraft({ ...draft, n64_emulation: e.target.checked })
        }
        className="accent-[#FF6B4A] w-4 h-4 shrink-0"
      />
    </label>
  </section>
);
