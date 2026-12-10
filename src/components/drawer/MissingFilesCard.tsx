import React from "react";
import { Download, FileWarning } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import type { GameEntry } from "../../types/mango";

interface MissingFilesCardProps {
  game: GameEntry;
  lang: Lang;
  busy: boolean;
  onReinstall: () => void;
}

/**
 * On the sheet of a game whose files are missing while its drive is there: what happened, and
 * the reinstall that repairs it (or how to make it possible, without a known repository).
 */
export const MissingFilesCard: React.FC<MissingFilesCardProps> = ({
  game,
  lang,
  busy,
  onReinstall,
}) => (
  <div
    className="rounded-2xl p-4 space-y-2.5"
    style={{
      background: "rgba(56, 189, 248, 0.10)",
      border: "1px solid rgba(56, 189, 248, 0.32)",
    }}
  >
    <div className="flex items-center gap-2 text-xs font-extrabold text-[var(--info)]">
      <FileWarning className="w-4 h-4 shrink-0" />
      <span>{t(lang, "drawer.missingFilesTitle")}</span>
    </div>
    <p
      className="text-xs leading-relaxed"
      style={{ color: "var(--text-secondary)" }}
    >
      {t(lang, game.repo ? "drawer.missingFilesDesc" : "drawer.missingFilesNoRepo")}
    </p>
    {game.repo && (
      <button
        onClick={onReinstall}
        disabled={busy}
        className="w-full py-2 rounded-xl text-xs font-bold text-white flex items-center justify-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50 disabled:cursor-default"
        style={{
          background: "var(--info-gradient)",
        }}
      >
        <Download className="w-3.5 h-3.5" />
        <span>
          {busy ? t(lang, "drawer.reinstalling") : t(lang, "drawer.reinstall")}
        </span>
      </button>
    )}
  </div>
);
