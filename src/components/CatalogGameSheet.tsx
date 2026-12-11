import React, { useRef } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  ExternalLink,
  FolderCog,
  Loader2,
  Star,
  X,
} from "lucide-react";
import { useConfirm } from "../hooks/useConfirm";
import { api } from "../lib/api";
import { isUnavailableStatus, projectAuthor, type CatalogGroup } from "../lib/catalogGroups";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { localizeCatalogItem, t, type Lang } from "../lib/i18n";
import type { CatalogItem, CatalogItemStatus } from "../types/mango";
import { ASKING, formatReleaseDate, installButtonStyle } from "./CatalogTile";
import { CoverArt } from "./CoverArt";

interface CatalogGameSheetProps {
  lang: Lang;
  group: CatalogGroup;
  status: Record<string, CatalogItemStatus>;
  installedRepos: Set<string>;
  installingId: string | null;
  blocked: boolean;
  /** `pickFolder`: ask where to install instead of using the default folder. */
  onInstall: (item: CatalogItem, pickFolder: boolean) => void;
  onOpenWebsite: (url: string) => void;
  onClose: () => void;
}

const pill = "px-2 py-0.5 rounded-full text-[10px] font-bold flex items-center gap-1";

/** "Choose a version": every project of one game, recommended one first. */
export const CatalogGameSheet: React.FC<CatalogGameSheetProps> = ({
  lang,
  group,
  status,
  installedRepos,
  installingId,
  blocked,
  onInstall,
  onOpenWebsite,
  onClose,
}) => {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  useDialog(dialogRef);
  // Downloaded again and laid over the game: not on a single press
  const { armed, press } = useConfirm();
  const cover = group.items.find((item) => item.cover_url)?.cover_url;
  const accent = group.items[0].accent_color;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-6 bg-black/65 backdrop-blur-sm"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="game-sheet-title"
        tabIndex={-1}
        className="w-full max-w-2xl max-h-[86vh] flex flex-col rounded-3xl overflow-hidden shadow-2xl animate-modal"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header: the game */}
        <div
          className="px-6 py-4 flex items-center justify-between gap-4 shrink-0"
          style={{
            background: `linear-gradient(135deg, ${accent}30 0%, transparent 75%)`,
            borderBottom: "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex items-center gap-4 min-w-0">
            <div
              className="relative w-16 h-16 rounded-2xl overflow-hidden shrink-0 shadow-lg"
              style={{ background: `linear-gradient(145deg, ${accent} 0%, #141821 100%)` }}
            >
              {cover && (
                <CoverArt sources={[api.thumbUrl(cover), cover]} alt={group.name} remote />
              )}
            </div>
            <div className="min-w-0">
              <h2 id="game-sheet-title" className="text-base font-extrabold leading-snug">
                {group.name}
              </h2>
              <div className="flex items-center gap-2 mt-1 flex-wrap">
                <span className="px-2 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider bg-black/55 text-white">
                  {group.platform}
                </span>
                <span className="text-xs" style={{ color: "var(--text-secondary)" }}>
                  {group.items.length > 1
                    ? t(lang, "cat.sheetSubtitle", { count: group.items.length })
                    : t(lang, "cat.sheetSubtitleOne")}
                </span>
              </div>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            title={t(lang, "common.close")}
            aria-label={t(lang, "common.close")}
            className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer shrink-0"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* One row per project */}
        <div className="p-5 overflow-y-auto mango-scroll flex-1 space-y-3">
          {group.items.map((item, idx) => {
            const st = status[item.id];
            const unavailable = isUnavailableStatus(st);
            const notFound = st?.state === "not_found";
            const installed = installedRepos.has(item.repo.toLowerCase());
            // Nothing to recommend when the game has a single project, and nothing Mango vouches
            // for in a catalog the player added
            const recommended =
              idx === 0 && !unavailable && !item.added && group.items.length > 1;
            const installing = installingId === item.id;
            const loc = localizeCatalogItem(lang, item);
            const date = st?.published_at ? formatReleaseDate(st.published_at, lang) : null;
            return (
              <div
                key={item.id}
                className="rounded-2xl p-4 space-y-2"
                style={{
                  background: "var(--bg-canvas)",
                  border: recommended
                    ? "1px solid rgba(255, 107, 74, 0.45)"
                    : "1px solid var(--border-subtle)",
                  opacity: unavailable ? 0.6 : 1,
                }}
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0 space-y-1">
                    <div className="flex items-center gap-1.5 flex-wrap">
                      <span className="text-sm font-extrabold mr-1">{item.project_name}</span>
                      {recommended && (
                        <span
                          className={pill}
                          style={{ background: "var(--accent-solid)", color: "#fff" }}
                          title={t(lang, item.recommended ? "cat.recommendedPick" : "cat.recommendedHint")}
                        >
                          <Star className="w-3 h-3" />
                          {t(lang, "cat.recommended")}
                        </span>
                      )}
                      {installed && (
                        <span
                          className={pill}
                          style={{ background: "var(--success-solid)", color: "#fff" }}
                        >
                          <CheckCircle2 className="w-3 h-3" />
                          {t(lang, "cat.installed")}
                        </span>
                      )}
                      {st?.prerelease && !unavailable && (
                        <span className={`${pill} bg-violet-600 text-white`}>
                          {t(lang, "cat.statusPrerelease")}
                        </span>
                      )}
                      {unavailable && (
                        <span
                          className={pill}
                          style={{
                            background: notFound ? "var(--danger-solid)" : "var(--warning-solid)",
                            color: "#fff",
                          }}
                        >
                          <AlertTriangle className="w-3 h-3" />
                          {t(lang, notFound ? "cat.statusNotFound" : "cat.statusNoRelease")}
                        </span>
                      )}
                    </div>
                    <div
                      className="text-[11px] tabular-nums"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {t(lang, "cat.byAuthor", { author: projectAuthor(item) })}
                      {st?.latest_tag ? ` · ${st.latest_tag}` : ""}
                      {date ? ` · ${date}` : ""}
                    </div>
                  </div>

                  <div className="flex items-center gap-1.5 shrink-0">
                    <button
                      type="button"
                      onClick={() => {
                        const install = () => onInstall(item, false);
                        if (installed) press(item.id, install);
                        else install();
                      }}
                      disabled={blocked || unavailable}
                      className={`py-1.5 px-3.5 rounded-2xl text-[11px] font-bold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-50 disabled:cursor-not-allowed ${
                        armed === item.id ? ASKING : ""
                      }`}
                      style={installButtonStyle(item.accent_color, installed, armed === item.id)}
                    >
                      {installing ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Download className="w-3.5 h-3.5" />
                      )}
                      <span>
                        {installing
                          ? t(lang, "cat.downloading")
                          : armed === item.id
                            ? t(lang, "cat.reinstallConfirm")
                            : installed
                              ? t(lang, "cat.reinstall")
                              : t(lang, "cat.install")}
                      </span>
                    </button>
                    <button
                      type="button"
                      onClick={() => onInstall(item, true)}
                      disabled={blocked || unavailable}
                      title={t(lang, "cat.installOtherFolder")}
                      aria-label={t(lang, "cat.installOtherFolder")}
                      className="p-1.5 rounded-2xl cursor-pointer hover:brightness-110 disabled:opacity-50 disabled:cursor-not-allowed"
                      style={{
                        background: "var(--bg-surface)",
                        border: "1px solid var(--border-subtle)",
                        color: "var(--text-secondary)",
                      }}
                    >
                      <FolderCog className="w-4 h-4" />
                    </button>
                    {item.website && (
                      <button
                        type="button"
                        onClick={() => onOpenWebsite(item.website!)}
                        title={t(lang, "cat.openWebsite")}
                        aria-label={t(lang, "cat.openWebsite")}
                        className="p-1.5 rounded-2xl cursor-pointer hover:brightness-110"
                        style={{
                          background: "var(--bg-surface)",
                          border: "1px solid var(--border-subtle)",
                          color: "var(--text-secondary)",
                        }}
                      >
                        <ExternalLink className="w-4 h-4" />
                      </button>
                    )}
                  </div>
                </div>

                {loc.description && (
                  <p className="text-xs leading-relaxed" style={{ color: "var(--text-secondary)" }}>
                    {loc.description}
                  </p>
                )}
                {unavailable && (
                  <p
                    className="text-[11px] font-semibold"
                    style={{ color: notFound ? "var(--danger)" : "var(--warning)" }}
                  >
                    {t(lang, notFound ? "cat.unavailableNotFound" : "cat.unavailableNoRelease")}
                  </p>
                )}
                {loc.tags.length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
                    {loc.tags.map((tag) => (
                      <span
                        key={tag}
                        className="px-2.5 py-0.5 rounded-full text-[10px] font-semibold"
                        style={{ background: "var(--bg-surface)", color: "var(--text-secondary)" }}
                      >
                        {tag}
                      </span>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
};
