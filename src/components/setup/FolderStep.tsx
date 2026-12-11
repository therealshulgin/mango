import React from "react";
import { FolderPlus, Loader2 } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import { ChoiceRow } from "./ChoiceRow";

interface FolderStepProps {
  lang: Lang;
  /** The folders listed, what each holds, and whether it is kept. */
  folders: { path: string; detail: string; on: boolean }[];
  searching: boolean;
  onToggle: (path: string) => void;
  onPickFolder: () => void;
  children?: React.ReactNode;
}

/** Folders to keep: those Mango finds on the drives, and any other the player adds. */
export const FolderStep: React.FC<FolderStepProps> = ({
  lang,
  folders,
  searching,
  onToggle,
  onPickFolder,
  children,
}) => (
  <>
    <div className="space-y-2.5">
      {folders.map((f) => (
        <ChoiceRow
          key={f.path}
          title={f.path}
          detail={f.detail}
          on={f.on}
          onToggle={() => onToggle(f.path)}
        />
      ))}
      {(searching || folders.length === 0) && (
        <div
          role="status"
          className="rounded-2xl px-4 py-5 flex items-center justify-center gap-2.5 text-sm"
          style={{
            border: "1px dashed var(--border-strong)",
            color: "var(--text-secondary)",
          }}
        >
          {searching && <Loader2 className="w-4 h-4 animate-spin text-[var(--info)]" />}
          {t(lang, searching ? "setup.searching" : "setup.noneFound")}
        </div>
      )}
    </div>

    {children}

    <button
      type="button"
      onClick={onPickFolder}
      className="self-center px-4 py-2 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
      style={{
        background: "var(--bg-surface)",
        border: "1px solid var(--border-strong)",
      }}
    >
      <FolderPlus className="w-3.5 h-3.5" style={{ color: "var(--accent-text)" }} />
      <span>{t(lang, "set.addDir")}</span>
    </button>
  </>
);
