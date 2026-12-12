import React from "react";
import { Hammer, Trash2 } from "lucide-react";
import { api } from "../../lib/api";
import { t, type Lang } from "../../lib/i18n";
import { PROGRAM_EXTENSIONS } from "../../lib/system";
import type { GameEntry } from "../../types/mango";

interface AdvancedTabProps {
  game: GameEntry;
  lang: Lang;
  editName: string;
  setEditName: React.Dispatch<React.SetStateAction<string>>;
  editExe: string;
  setEditExe: React.Dispatch<React.SetStateAction<string>>;
  editArgs: string;
  setEditArgs: React.Dispatch<React.SetStateAction<string>>;
  editRepo: string;
  setEditRepo: React.Dispatch<React.SetStateAction<string>>;
  confirmRemove: boolean;
  onSaveAdvanced: () => void;
  onOpenPrepare: () => void;
  onRemoveClick: () => void;
}

/**
 * The advanced tab: the game's name, executable, launch arguments and repository, its
 * preparation to run again, and its removal from the library.
 */
export const AdvancedTab: React.FC<AdvancedTabProps> = ({
  game,
  lang,
  editName,
  setEditName,
  editExe,
  setEditExe,
  editArgs,
  setEditArgs,
  editRepo,
  setEditRepo,
  confirmRemove,
  onSaveAdvanced: handleSaveAdvanced,
  onOpenPrepare,
  onRemoveClick: handleRemoveClick,
}) => (
  <div className="space-y-4">
    <div className="space-y-1.5">
      <label className="text-xs font-semibold">
        {t(lang, "drawer.displayName")}
      </label>
      <input
        value={editName}
        onChange={(e) => setEditName(e.target.value)}
        className="w-full px-3.5 py-2 rounded-xl text-sm outline-none"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      />
    </div>

    <div className="space-y-1.5">
      <label className="text-xs font-semibold">
        {t(lang, "drawer.executable")}
      </label>
      <div className="flex gap-2">
        <input
          value={editExe}
          onChange={(e) => setEditExe(e.target.value)}
          className="flex-1 px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        />
        <button
          onClick={async () => {
            const p = await api.pickFile(t(lang, "drawer.pickExe"), PROGRAM_EXTENSIONS);
            if (p) setEditExe(p);
          }}
          className="px-3 py-2 rounded-xl text-xs font-semibold cursor-pointer"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-strong)",
          }}
        >
          {t(lang, "drawer.browse")}
        </button>
      </div>
    </div>

    <div className="space-y-1.5">
      <label className="text-xs font-semibold">
        {t(lang, "drawer.launchArgs")}{" "}
        <span
          className="font-normal"
          style={{ color: "var(--text-muted)" }}
        >
          {t(lang, "drawer.launchArgsHint")}
        </span>
      </label>
      <input
        value={editArgs}
        onChange={(e) => setEditArgs(e.target.value)}
        placeholder="--play"
        className="w-full px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      />
    </div>

    <div className="space-y-1.5">
      <label className="text-xs font-semibold">
        {t(lang, "drawer.repoLabel")} (GitHub <code>owner/repo</code> /{" "}
        <code>forgejo:host/owner/repo</code>)
      </label>
      <input
        value={editRepo}
        onChange={(e) => setEditRepo(e.target.value)}
        placeholder="valentderah/totk-pc-recomp"
        className="w-full px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      />
    </div>

    <button
      onClick={handleSaveAdvanced}
      className="w-full py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer"
      style={{
        background:
          "var(--accent-gradient)",
      }}
    >
      {t(lang, "drawer.saveChanges")}
    </button>

    {game.prepare_program && (
      <button
        onClick={onOpenPrepare}
        className="w-full py-2.5 rounded-2xl text-xs font-bold flex items-center justify-center gap-2 cursor-pointer hover:brightness-110"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-strong)",
        }}
      >
        <Hammer className="w-3.5 h-3.5 text-[var(--warning)]" />
        <span>{t(lang, "drawer.rebuildBtn")}</span>
      </button>
    )}

    <div
      className="pt-4 mt-4 flex items-center justify-between"
      style={{ borderTop: "1px solid var(--border-subtle)" }}
    >
      <div className="text-xs" style={{ color: "var(--text-muted)" }}>
        {t(lang, "drawer.removeDesc")}
      </div>
      <button
        type="button"
        onClick={handleRemoveClick}
        className={`px-3.5 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all shrink-0 ${
          confirmRemove
            ? "bg-red-600 text-white"
            : "text-[var(--danger)] bg-red-500/10 hover:bg-red-500/20"
        }`}
      >
        <Trash2 className="w-3.5 h-3.5" />
        <span>
          {confirmRemove
            ? t(lang, "drawer.removeConfirm")
            : t(lang, "drawer.removeBtn")}
        </span>
      </button>
    </div>
  </div>
);
