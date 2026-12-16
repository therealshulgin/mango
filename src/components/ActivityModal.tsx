import React, { useMemo, useRef } from "react";
import { BarChart3, Clock, Gamepad2, Star, Trophy, X } from "lucide-react";
import { computeActivityStats } from "../lib/activityStats";
import { formatPlaytime } from "../lib/api";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { PLATFORM_ACCENT } from "../lib/emulators";
import { t, type Lang } from "../lib/i18n";
import type { Platform } from "../lib/platforms";
import { sounds } from "../lib/sounds";
import type { GameEntry } from "../types/mango";

interface ActivityModalProps {
  lang: Lang;
  library: GameEntry[];
  onClose: () => void;
  onSelectGame: (gameId: string) => void;
}

/** Local Nintendo-inspired Activity Log summarizing playtime, top titles, and recent sessions. */
export const ActivityModal: React.FC<ActivityModalProps> = ({
  lang,
  library,
  onClose,
  onSelectGame,
}) => {
  const panelRef = useRef<HTMLDivElement | null>(null);
  useDialog(panelRef);

  const stats = useMemo(() => computeActivityStats(library), [library]);

  const formatDate = (iso?: string | null) => {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    return d.toLocaleDateString(lang === "en" ? "en-US" : "fr-FR", {
      month: "short",
      day: "numeric",
    });
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm p-4"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="activity-modal-title"
        data-activity-modal="true"
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[720px] max-h-[85vh] rounded-[28px] flex flex-col overflow-hidden shadow-2xl animate-fade-up"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
      >
        {/* Header */}
        <div
          className="px-6 py-4 flex items-center justify-between gap-3 shrink-0"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-2.5">
            <div
              className="w-9 h-9 rounded-2xl flex items-center justify-center text-white"
              style={{ background: "var(--accent-gradient)" }}
            >
              <BarChart3 className="w-4 h-4" />
            </div>
            <div>
              <h2 id="activity-modal-title" className="text-base font-extrabold tracking-tight">
                {t(lang, "activity.title")}
              </h2>
              <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                {t(lang, "activity.subtitle")}
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={t(lang, "common.close")}
            className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body */}
        <div className="p-6 overflow-y-auto space-y-5">
          {/* KPI strip */}
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
            {[
              {
                icon: Clock,
                color: "var(--accent-text)",
                label: t(lang, "activity.totalTime"),
                value: formatPlaytime(stats.totalSeconds, lang),
              },
              {
                icon: Trophy,
                color: "var(--info)",
                label: t(lang, "activity.playedGames"),
                value: `${stats.playedGames} / ${stats.totalGames}`,
              },
              {
                icon: Star,
                color: "#FBBF24",
                label: t(lang, "lib.favorites"),
                value: String(stats.favoriteCount),
              },
              {
                icon: Gamepad2,
                color: "var(--teal)",
                label: t(lang, "activity.split"),
                value: `${stats.recompCount} · ${stats.emulatedCount}`,
              },
            ].map((kpi) => {
              const Icon = kpi.icon;
              return (
                <div
                  key={kpi.label}
                  className="rounded-2xl p-3.5 space-y-1"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <div
                    className="text-[11px] font-semibold flex items-center gap-1.5"
                    style={{ color: "var(--text-muted)" }}
                  >
                    <Icon className="w-3.5 h-3.5" style={{ color: kpi.color }} />
                    <span className="truncate">{kpi.label}</span>
                  </div>
                  <div className="text-lg font-extrabold tabular-nums">{kpi.value}</div>
                </div>
              );
            })}
          </div>

          {/* Per-console breakdown */}
          {stats.byPlatform.length > 0 && (
            <div
              className="rounded-2xl p-4 space-y-3"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="text-xs font-extrabold">{t(lang, "activity.byConsole")}</div>
              <div className="space-y-2.5">
                {stats.byPlatform.map((row) => {
                  const accent = PLATFORM_ACCENT[row.platform as Platform] ?? "#FF6B4A";
                  const pct = Math.max(4, Math.round(row.share * 100));
                  return (
                    <div key={row.platform} className="space-y-1">
                      <div className="flex items-center justify-between text-xs">
                        <span className="font-bold flex items-center gap-2">
                          <span
                            className="w-2.5 h-2.5 rounded-full"
                            style={{ background: accent }}
                          />
                          {row.platform}
                          <span
                            className="text-[11px] font-medium"
                            style={{ color: "var(--text-muted)" }}
                          >
                            ({row.count})
                          </span>
                        </span>
                        <span
                          className="font-semibold tabular-nums text-[11px]"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          {formatPlaytime(row.seconds, lang)}
                        </span>
                      </div>
                      <div
                        className="h-2 rounded-full overflow-hidden"
                        style={{ background: "var(--bg-surface)" }}
                      >
                        <div
                          className="h-full rounded-full transition-all"
                          style={{ width: `${pct}%`, background: accent }}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* Top played & Recent sessions */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <div
              className="rounded-2xl p-4 space-y-2.5"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="text-xs font-extrabold">{t(lang, "activity.mostPlayed")}</div>
              {stats.topGames.length === 0 ? (
                <p className="text-xs" style={{ color: "var(--text-muted)" }}>
                  {t(lang, "activity.noPlaytimeYet")}
                </p>
              ) : (
                <div className="space-y-1.5">
                  {stats.topGames.map((g, idx) => (
                    <button
                      key={g.id}
                      type="button"
                      onClick={() => {
                        sounds.confirm();
                        onSelectGame(g.id);
                      }}
                      className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-left cursor-pointer hover:bg-[var(--hover-bg)] transition-colors"
                    >
                      <span className="min-w-0 flex items-center gap-2">
                        <span
                          className="text-[11px] font-extrabold tabular-nums w-4"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {idx + 1}.
                        </span>
                        <span className="text-xs font-bold truncate">{g.name}</span>
                      </span>
                      <span
                        className="text-[11px] font-semibold tabular-nums shrink-0"
                        style={{ color: "var(--accent-text)" }}
                      >
                        {formatPlaytime(g.playtime_seconds, lang)}
                      </span>
                    </button>
                  ))}
                </div>
              )}
            </div>

            <div
              className="rounded-2xl p-4 space-y-2.5"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="text-xs font-extrabold">{t(lang, "activity.recentSessions")}</div>
              {stats.recentGames.length === 0 ? (
                <p className="text-xs" style={{ color: "var(--text-muted)" }}>
                  {t(lang, "activity.noSessionsYet")}
                </p>
              ) : (
                <div className="space-y-1.5">
                  {stats.recentGames.map((g) => (
                    <button
                      key={g.id}
                      type="button"
                      onClick={() => {
                        sounds.confirm();
                        onSelectGame(g.id);
                      }}
                      className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-left cursor-pointer hover:bg-[var(--hover-bg)] transition-colors"
                    >
                      <span className="text-xs font-bold truncate">{g.name}</span>
                      <span
                        className="text-[11px] font-semibold tabular-nums shrink-0"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {formatDate(g.last_played)}
                      </span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
