import React from "react";
import { FolderPlus } from "lucide-react";
import { api } from "../../lib/api";
import { dumpsOf } from "../../lib/dumps";
import { t, type Lang } from "../../lib/i18n";
import { exampleFolder } from "../../lib/system";
import type { MangoConfig } from "../../types/mango";
import { FolderList } from "./FolderList";
import { useFolderContents } from "./useFolderContents";

interface DumpDirsSectionProps {
  lang: Lang;
  draft: MangoConfig;
  onAddDumpDir: () => void;
  onRemoveDumpDir: (dir: string) => void;
}

/**
 * The dump folders searched during preparation, subfolders included, and by emulation, with what
 * Mango sees in each: most of it never shows in the library.
 */
export const DumpDirsSection: React.FC<DumpDirsSectionProps> = ({
  lang,
  draft,
  onAddDumpDir: handleAddDumpDir,
  onRemoveDumpDir: handleRemoveDumpDir,
}) => {
  const contents = useFolderContents(draft.dump_dirs, api.inspectDumpFolder);
  const holds = (dir: string) => {
    const found = contents[dir];
    if (found === undefined) return t(lang, "setup.looking");
    return found ? dumpsOf(lang, found) : t(lang, "setup.noDump");
  };

  return (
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
        <FolderList
          lang={lang}
          folders={draft.dump_dirs.map((path) => ({ path, holds: holds(path) }))}
          empty={
            <>
              {t(lang, "set.noDumpDirs")} <code>{exampleFolder("Dumps")}</code>.
            </>
          }
          onRemove={handleRemoveDumpDir}
        />
      </div>
    </section>
  );
};
