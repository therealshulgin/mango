import React from "react";
import { Check, FolderOpen, HardDrive } from "lucide-react";
import { formatRoom, isWithin } from "../../lib/api";
import { t, type Lang } from "../../lib/i18n";
import { LINUX } from "../../lib/system";
import type { InstallDrive } from "../../types/mango";

interface InstallStepProps {
  lang: Lang;
  drives: InstallDrive[];
  folder: string;
  onChoose: (folder: string) => void;
  onPickFolder: () => void;
}

/** Where games go: one of the disks, with the room left on each, or any other folder. */
export const InstallStep: React.FC<InstallStepProps> = ({
  lang,
  drives,
  folder,
  onChoose,
  onPickFolder,
}) => {
  // The disk the folder is on: on Linux, one may be mounted in a folder of another
  const chosen = drives
    .filter((drive) => isWithin(folder, drive.letter))
    .sort((a, b) => b.letter.length - a.letter.length)[0];
  return (
    <>
      {drives.length > 0 && (
        <div className="flex flex-wrap justify-center gap-3">
          {drives.map((drive) => {
            const on = drive === chosen;
            // A letter on Windows; on Linux the folder of the disk: its name, or the home folder
            const [title, under] = LINUX
              ? [drive.label || t(lang, "setup.homeFolder"), drive.letter]
              : [t(lang, "setup.drive", { letter: drive.letter }), drive.label];
            const used = drive.total_bytes > 0 ? 1 - drive.free_bytes / drive.total_bytes : 0;
            return (
              <button
                key={drive.letter}
                type="button"
                aria-pressed={on}
                onClick={() => onChoose(drive.folder)}
                className="w-[164px] text-left rounded-2xl p-3.5 cursor-pointer transition-all hover:brightness-105"
                style={{
                  background: "var(--bg-surface)",
                  border: on
                    ? "1px solid rgba(255, 107, 74, 0.7)"
                    : "1px solid var(--border-subtle)",
                }}
              >
                <span className="flex items-center justify-between">
                  <HardDrive
                    className="w-5 h-5"
                    style={{ color: on ? "var(--accent-text)" : "var(--text-muted)" }}
                  />
                  {on && (
                    <span
                      className="w-5 h-5 rounded-full flex items-center justify-center text-white"
                      style={{ background: "var(--accent-gradient)" }}
                    >
                      <Check className="w-3 h-3" />
                    </span>
                  )}
                </span>
                <span className="block mt-2.5 text-sm font-bold truncate">{title}</span>
                <span
                  className="block text-[11px] h-4 truncate"
                  style={{ color: "var(--text-muted)" }}
                >
                  {under}
                </span>
                <span
                  className="block mt-2 h-1 rounded-full overflow-hidden"
                  style={{ background: "var(--border-strong)" }}
                >
                  <span
                    className="block h-full rounded-full"
                    style={{
                      width: `${Math.round(used * 100)}%`,
                      background: on ? "var(--accent-primary)" : "var(--text-muted)",
                    }}
                  />
                </span>
                <span
                  className="block mt-1.5 text-xs font-semibold"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {t(lang, "setup.free", { size: formatRoom(drive.free_bytes, lang) })}
                </span>
              </button>
            );
          })}
        </div>
      )}

      <div
        className="flex items-center gap-3 pl-4 pr-2.5 py-2.5 rounded-2xl"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <FolderOpen className="w-4 h-4 shrink-0" style={{ color: "var(--accent-text)" }} />
        <span className="flex-1 min-w-0 text-sm font-semibold truncate select-text" title={folder}>
          {folder}
        </span>
        <button
          type="button"
          onClick={onPickFolder}
          className="px-4 py-2 rounded-xl text-xs font-bold cursor-pointer shrink-0 hover:brightness-110"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-strong)",
          }}
        >
          {t(lang, "setup.otherFolder")}
        </button>
      </div>
    </>
  );
};
