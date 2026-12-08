import React from "react";
import {
  ArrowRight,
  ArrowUpCircle,
  CheckCircle2,
  ExternalLink,
  Loader2,
  RefreshCw,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameEntry, UpdateInfo } from "../types/mango";

interface UpdatesModalProps {
  lang: Lang;
  library: GameEntry[];
  updates: Record<string, UpdateInfo>;
  checking: boolean;
  updatingGameId: string | null;
  onClose: () => void;
  onCheckAll: () => void;
  onRunUpdate: (game: GameEntry) => void;
  onUpdateAll: (games: GameEntry[]) => void;
}

export const UpdatesModal: React.FC<UpdatesModalProps> = ({
  lang,
  library,
  updates,
  checking,
  updatingGameId,
  onClose,
  onCheckAll,
  onRunUpdate,
  onUpdateAll,
}) => {
  const tracked = library.filter((g) => !g.hidden && !g.offline && Boolean(g.repo));
  const pending = tracked.filter((g) => updates[g.id]?.has_update);
  const upToDate = tracked.filter((g) => !updates[g.id]?.has_update);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-6 bg-black/65 backdrop-blur-sm"
      onClick={onClose}
    >
      <div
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
                color: pending.length > 0 ? "#FF5442" : "#4ADE80",
              }}
            >
              <ArrowUpCircle className="w-5 h-5" />
            </div>
            <div>
              <h2 className="text-base font-extrabold">{t(lang, "upd.title")}</h2>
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
              onClick={onClose}
              className="p-2 rounded-full hover:bg-white/10 cursor-pointer"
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
                    <span className="text-xs font-extrabold uppercase tracking-wider text-[#FF6B4A]">
                      {t(lang, "upd.availableSection", { count: pending.length })}
                    </span>
                    {pending.length > 1 && (
                      <button
                        onClick={() => {
                          sounds.confirm();
                          onUpdateAll(pending);
                        }}
                        disabled={Boolean(updatingGameId)}
                        className="px-3.5 py-1.5 rounded-full text-xs font-bold text-white cursor-pointer hover:brightness-110 disabled:opacity-50"
                        style={{
                          background:
                            "linear-gradient(135deg, var(--accent-primary), #FF8E3C)",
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
                            <div className="flex items-center gap-2">
                              <span
                                className="w-2.5 h-2.5 rounded-full shrink-0"
                                style={{ background: game.accent_color }}
                              />
                              <span className="text-sm font-extrabold truncate">
                                {game.name}
                              </span>
                            </div>
                            <div
                              className="text-xs font-mono flex items-center gap-1.5"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              <span>
                                {game.installed_version
                                  ? `v${game.installed_version.replace(/^v/i, "")}`
                                  : t(lang, "upd.versionUnknown")}
                              </span>
                              <ArrowRight className="w-3 h-3 text-[#FF6B4A]" />
                              <span className="font-bold text-[#FF6B4A]">
                                {info.latest_version}
                              </span>
                              {info.release_url && (
                                <button
                                  onClick={() =>
                                    api.openExternalUrl(info.release_url)
                                  }
                                  className="ml-2 text-[11px] font-sans font-semibold text-[#38BDF8] flex items-center gap-1 hover:underline cursor-pointer"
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
                            disabled={Boolean(updatingGameId)}
                            className="px-4 py-2 rounded-2xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50 shrink-0"
                            style={{ background: "#FF5442" }}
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
                <div className="rounded-2xl p-4 bg-emerald-500/10 border border-emerald-500/25 text-emerald-400 text-xs font-bold flex items-center gap-2">
                  <CheckCircle2 className="w-4 h-4 shrink-0" />
                  <span>{t(lang, "upd.allUpToDateEmpty")}</span>
                </div>
              )}

              {/* Up-to-date Games */}
              {upToDate.length > 0 && (
                <section className="space-y-2">
                  <div
                    className="text-xs font-bold uppercase tracking-wider"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {t(lang, "upd.upToDateSection", { count: upToDate.length })}
                  </div>
                  <div className="space-y-1.5">
                    {upToDate.map((game) => {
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
                            <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                            <span className="text-xs font-bold truncate">
                              {game.name}
                            </span>
                          </div>
                          <div className="flex items-center gap-2 shrink-0">
                            <span
                              className="text-[11px] font-mono"
                              style={{ color: "var(--text-muted)" }}
                            >
                              {game.installed_version
                                ? `v${game.installed_version.replace(/^v/i, "")}`
                                : info?.latest_version || "—"}
                            </span>
                            {info?.release_url && (
                              <button
                                onClick={() =>
                                  api.openExternalUrl(info.release_url)
                                }
                                title={t(lang, "upd.openRelease")}
                                className="p-1 rounded-lg hover:bg-white/10 cursor-pointer opacity-70 hover:opacity-100"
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
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
};
