import React, { useRef } from "react";
import {
  ArrowRight,
  ArrowUpCircle,
  CheckCircle2,
  CircleHelp,
  ExternalLink,
  Loader2,
  RefreshCw,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { projectOf } from "../lib/catalogGroups";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import { sortByUpdate } from "../lib/updates";
import type { CatalogItem, GameEntry, UpdateInfo } from "../types/mango";

interface UpdatesModalProps {
  lang: Lang;
  library: GameEntry[];
  /** Where each game's project is named. */
  catalog: CatalogItem[];
  updates: Record<string, UpdateInfo>;
  checking: boolean;
  updatingGameId: string | null;
  busy?: boolean;
  onClose: () => void;
  onCheckAll: () => void;
  onRunUpdate: (game: GameEntry) => void;
  onUpdateAll: (games: GameEntry[]) => void;
  onToast?: (msg: string) => void;
}

export const UpdatesModal: React.FC<UpdatesModalProps> = ({
  lang,
  library,
  catalog,
  updates,
  checking,
  updatingGameId,
  busy = false,
  onClose,
  onCheckAll,
  onRunUpdate,
  onUpdateAll,
  onToast,
}) => {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  useDialog(dialogRef);
  const opBlocked = Boolean(updatingGameId) || busy;
  const openRelease = (url: string) => {
    api.openExternalUrl(url).catch((e) => {
      onToast?.(formatBackendError(lang, e));
    });
  };
  const { tracked, pending, upToDate, unchecked } = sortByUpdate(library, updates);
  // The console, in the game's colour as in its sheet: one game may be on several
  const consolePill = (game: GameEntry) => (
    <span
      className="px-2 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider text-white shrink-0"
      style={{ background: game.accent_color }}
    >
      {game.platform}
    </span>
  );

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-6 bg-black/65 backdrop-blur-sm"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="updates-modal-title"
        tabIndex={-1}
        className="w-full max-w-2xl max-h-[82vh] rounded-3xl overflow-hidden flex flex-col animate-modal shadow-2xl"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div
          className="px-6 py-4 flex items-center justify-between gap-3"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-3">
            <div
              className="w-9 h-9 rounded-2xl flex items-center justify-center"
              style={{
                background:
                  pending.length > 0
                    ? "rgba(255, 84, 66, 0.16)"
                    : "rgba(34, 197, 94, 0.14)",
                color: pending.length > 0 ? "var(--danger-solid)" : "var(--success)",
              }}
            >
              <ArrowUpCircle className="w-5 h-5" />
            </div>
            <div>
              <h2 id="updates-modal-title" className="text-base font-extrabold">
                {t(lang, "upd.title")}
              </h2>
              <p className="text-xs" style={{ color: "var(--text-muted)" }}>
                {t(lang, "upd.subtitle")}
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              onClick={onCheckAll}
              disabled={checking}
              className="px-3.5 py-1.5 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-strong)",
                color: "var(--text-primary)",
              }}
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${checking ? "animate-spin" : ""}`}
              />
              <span>
                {checking ? t(lang, "upd.checking") : t(lang, "upd.checkNow")}
              </span>
            </button>

            <button
              type="button"
              onClick={onClose}
              title={t(lang, "common.close")}
              aria-label={t(lang, "common.close")}
              className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Body */}
        <div className="p-6 overflow-y-auto mango-scroll flex-1 space-y-5">
          {tracked.length === 0 ? (
            <div
              className="rounded-2xl p-6 text-center text-xs"
              style={{
                background: "var(--bg-canvas)",
                color: "var(--text-muted)",
              }}
            >
              {t(lang, "upd.noTrackedGames")}
            </div>
          ) : (
            <>
              {/* Available Updates */}
              {pending.length > 0 ? (
                <section className="space-y-2.5">
                  <div className="flex items-center justify-between">
                    <span className="text-xs font-extrabold uppercase tracking-wider text-[var(--accent-text)]">
                      {t(lang, "upd.availableSection", { count: pending.length })}
                    </span>
                    {pending.length > 1 && (
                      <button
                        onClick={() => {
                          sounds.confirm();
                          onUpdateAll(pending);
                        }}
                        disabled={opBlocked}
                        className="px-3.5 py-1.5 rounded-full text-xs font-bold text-white cursor-pointer hover:brightness-110 disabled:opacity-50"
                        style={{
                          background:
                            "var(--accent-gradient)",
                        }}
                      >
                        {t(lang, "upd.updateAll", { count: pending.length })}
                      </button>
                    )}
                  </div>

                  <div className="space-y-2.5">
                    {pending.map((game) => {
                      const info = updates[game.id];
                      const busy = updatingGameId === game.id;
                      return (
                        <div
                          key={game.id}
                          className="rounded-2xl p-4 flex flex-wrap items-center justify-between gap-3"
                          style={{
                            background: "rgba(255, 84, 66, 0.08)",
                            border: "1px solid rgba(255, 84, 66, 0.3)",
                          }}
                        >
                          <div className="min-w-0 space-y-1">
                            <div className="flex items-center gap-2 min-w-0">
                              {consolePill(game)}
                              <span className="text-sm font-extrabold truncate">
                                {game.name}
                              </span>
                            </div>
                            <div
                              className="text-xs font-mono flex flex-wrap items-center gap-x-1.5 gap-y-0.5"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              {projectOf(game, catalog) && (
                                <span className="font-sans font-semibold mr-1.5">
                                  {projectOf(game, catalog)}
                                </span>
                              )}
                              <span>
                                {game.installed_version
                                  ? `v${game.installed_version.replace(/^v/i, "")}`
                                  : t(lang, "upd.versionUnknown")}
                              </span>
                              <ArrowRight className="w-3 h-3 text-[var(--accent-text)]" />
                              <span className="font-bold text-[var(--accent-text)]">
                                {info.latest_version}
                              </span>
                              {info.release_url && (
                                <button
                                  onClick={() => openRelease(info.release_url)}
                                  className="ml-2 text-[11px] font-sans font-semibold text-[var(--info)] flex items-center gap-1 hover:underline cursor-pointer"
                                >
                                  <span>{t(lang, "upd.openRelease")}</span>
                                  <ExternalLink className="w-3 h-3" />
                                </button>
                              )}
                            </div>
                          </div>

                          <button
                            onClick={() => {
                              sounds.confirm();
                              onRunUpdate(game);
                            }}
                            disabled={opBlocked}
                            className="px-4 py-2 rounded-2xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50 shrink-0"
                            style={{ background: "var(--danger-solid)" }}
                          >
                            {busy ? (
                              <Loader2 className="w-3.5 h-3.5 animate-spin" />
                            ) : (
                              <ArrowUpCircle className="w-3.5 h-3.5" />
                            )}
                            <span>
                              {busy
                                ? t(lang, "upd.updatingBtn")
                                : t(lang, "upd.updateBtn")}
                            </span>
                          </button>
                        </div>
                      );
                    })}
                  </div>
                </section>
              ) : (
                unchecked.length === 0 && (
                  <div className="rounded-2xl p-4 bg-emerald-500/10 border border-emerald-500/25 text-[var(--success)] text-xs font-bold flex items-center gap-2">
                    <CheckCircle2 className="w-4 h-4 shrink-0" />
                    <span>{t(lang, "upd.allUpToDateEmpty")}</span>
                  </div>
                )
              )}

              {/* Games nothing is known of, then up-to-date ones */}
              {(
                [
                  ["upd.uncheckedSection", unchecked, CircleHelp, "var(--text-muted)"],
                  ["upd.upToDateSection", upToDate, CheckCircle2, "var(--success)"],
                ] as const
              ).map(([title, games, Icon, color]) => games.length > 0 && (
                <section key={title} className="space-y-2">
                  <div
                    className="text-xs font-bold uppercase tracking-wider"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {t(lang, title, { count: games.length })}
                  </div>
                  <div className="space-y-1.5">
                    {games.map((game) => {
                      const info = updates[game.id];
                      return (
                        <div
                          key={game.id}
                          className="rounded-2xl px-4 py-2.5 flex items-center justify-between gap-2"
                          style={{
                            background: "var(--bg-canvas)",
                            border: "1px solid var(--border-subtle)",
                          }}
                        >
                          <div className="flex items-center gap-2 min-w-0">
                            <Icon className="w-3.5 h-3.5 shrink-0" style={{ color }} />
                            {consolePill(game)}
                            <span className="text-xs font-bold truncate">
                              {game.name}
                            </span>
                            {projectOf(game, catalog) && (
                              <span
                                className="text-[11px] font-semibold truncate"
                                style={{ color: "var(--text-muted)" }}
                              >
                                {projectOf(game, catalog)}
                              </span>
                            )}
                          </div>
                          <div className="flex items-center gap-2 shrink-0">
                            <span
                              className="text-[11px] font-mono"
                              style={{ color: "var(--text-muted)" }}
                            >
                              {game.installed_version
                                ? `v${game.installed_version.replace(/^v/i, "")}`
                                : info?.latest_version || "-"}
                            </span>
                            {info?.release_url && (
                              <button
                                onClick={() => openRelease(info.release_url)}
                                title={t(lang, "upd.openRelease")}
                                className="p-1 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer opacity-70 hover:opacity-100"
                              >
                                <ExternalLink className="w-3 h-3" />
                              </button>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </section>
              ))}
            </>
          )}
        </div>
      </div>
    </div>
  );
};
