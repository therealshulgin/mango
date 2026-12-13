import React, { useEffect, useRef } from "react";
import { Trash2 } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";

interface FolderListProps {
  lang: Lang;
  /** Each folder, and what it holds in a few words. */
  folders: { path: string; holds: string }[];
  /** What is shown when there is none. */
  empty: React.ReactNode;
  onRemove: (path: string) => void;
}

/** The folders of a setting, what each holds, and a button to take it out. */
export const FolderList: React.FC<FolderListProps> = ({ lang, folders, empty, onRemove }) => {
  // One just added comes last, maybe below what the window shows
  const lastRef = useRef<HTMLDivElement | null>(null);
  const countRef = useRef(folders.length);
  useEffect(() => {
    if (folders.length > countRef.current) lastRef.current?.scrollIntoView({ block: "nearest" });
    countRef.current = folders.length;
  }, [folders.length]);

  return (
    <>
      {folders.length === 0 && (
        <div
          className="rounded-2xl p-4 text-xs text-center"
          style={{
            background: "var(--bg-canvas)",
            color: "var(--text-muted)",
          }}
        >
          {empty}
        </div>
      )}
      {folders.map(({ path, holds }, i) => (
        <div
          key={path}
          ref={i === folders.length - 1 ? lastRef : undefined}
          className="scroll-m-4 flex items-center justify-between gap-3 px-4 py-2.5 rounded-2xl"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1 min-w-0">
            <span className="text-xs font-mono truncate select-text">{path}</span>
            <span
              className="px-2 py-0.5 rounded-full text-[10px] font-semibold"
              style={{
                background: "var(--bg-surface)",
                color: "var(--text-muted)",
              }}
            >
              {holds}
            </span>
          </div>
          <button
            type="button"
            onClick={() => onRemove(path)}
            title={t(lang, "drawer.removeBtn")}
            aria-label={t(lang, "drawer.removeBtn")}
            className="p-1.5 rounded-xl text-[var(--danger)] hover:bg-red-500/15 cursor-pointer shrink-0"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        </div>
      ))}
    </>
  );
};
