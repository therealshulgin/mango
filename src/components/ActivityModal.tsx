import React, { useEffect, useMemo, useRef, useState } from "react";
import { BarChart3, Clock, Gamepad2, Star, Trophy, X } from "lucide-react";
import { computePeriodActivity, type ActivityPeriod } from "../lib/activityStats";
import { api, formatPlaytime } from "../lib/api";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { PLATFORM_ACCENT } from "../lib/emulators";
import { t, type Lang, type TranslationKey } from "../lib/i18n";
import type { Platform } from "../lib/platforms";
import { sounds } from "../lib/sounds";
import type { GameEntry, PlaySession } from "../types/mango";

interface ActivityModalProps {
  lang: Lang;
  library: GameEntry[];
  onClose: () => void;
  onSelectGame: (gameId: string) => void;
}

const PERIODS: readonly { id: ActivityPeriod; labelKey: TranslationKey }[] = [
  { id: "7d", labelKey: "activity.period7d" },
  { id: "30d", labelKey: "activity.period30d" },
  { id: "all", labelKey: "activity.periodAll" },
];

/** A time played: none is 0 min here, not "New" as for a game never started. */
function playedTime(seconds: number, lang: Lang): string {
  if (seconds >= 60) return formatPlaytime(seconds, lang);
  return seconds > 0 ? "< 1 min" : "0 min";
}

/** Local Nintendo-inspired Activity Log summarizing playtime, 3DS-style daily charts, and top titles. */
export const ActivityModal: React.FC<ActivityModalProps> = ({
  lang,
  library,
  onClose,
  onSelectGame,
}) => {
  const panelRef = useRef<HTMLDivElement | null>(null);
  const [period, setPeriod] = useState<ActivityPeriod>("all");
  const [sessions, setSessions] = useState<PlaySession[]>([]);

  useDialog(panelRef, {
    onTab: (delta) => {
      sounds.tick();
      setPeriod((prev) => {
        const idx = PERIODS.findIndex((p) => p.id === prev);
        return PERIODS[(idx + delta + PERIODS.length) % PERIODS.length].id;
      });
      return true;
    },
  });

  useEffect(() => {
    let cancelled = false;
    api
      .listPlaySessions()
      .then((list) => {
        if (!cancelled) setSessions(list);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  const stats = useMemo(
    () => computePeriodActivity(library, sessions, period, lang),
    [library, sessions, period, lang]
  );

  const libraryIds = useMemo(() => new Set(library.map((g) => g.id)), [library]);
  const maxBucketSeconds = useMemo(
    () => Math.max(0, ...stats.buckets.map((b) => b.seconds)),
    [stats.buckets]
  );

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
        className="w-full max-w-[740px] max-h-[86vh] rounded-[28px] flex flex-col overflow-hidden shadow-2xl animate-fade-up"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
      >
        {/* Header */}
        <div
          className="px-6 py-4 flex flex-wrap items-center justify-between gap-3 shrink-0"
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

          <div className="flex items-center gap-2">
            <div
              className="flex items-center gap-1 p-1 rounded-full"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {PERIODS.map((p) => {
                const active = period === p.id;
                return (
                  <button
                    key={p.id}
                    type="button"
                    data-activity-period={p.id}
                    aria-pressed={active}
                    onClick={() => {
                      sounds.tick();
                      setPeriod(p.id);
                    }}
                    className="px-2.5 py-1 rounded-full text-[11px] font-bold cursor-pointer transition-all"
                    style={
                      active
                        ? { background: "var(--accent-solid)", color: "#fff" }
                        : { color: "var(--text-secondary)" }
                    }
                  >
                    {t(lang, p.labelKey)}
                  </button>
                );
              })}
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
                value: playedTime(stats.totalSeconds, lang),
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

          {/* 3DS / Wii U style Playtime Timeline Chart */}
          {(period !== "all" || maxBucketSeconds > 0) && (
            <div
              data-activity-chart="true"
              className="rounded-2xl p-4 space-y-3"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs font-extrabold">
                  {/* All time draws one bar a month, for the last six */}
                  {t(lang, period === "all" ? "activity.timelineMonthly" : "activity.timeline")}
                </span>
                <span
                  className="text-[11px] font-semibold tabular-nums"
                  style={{ color: "var(--text-muted)" }}
                >
                  {t(lang, "activity.sessionsCount", { count: stats.sessionCount })}
                </span>
              </div>
              {maxBucketSeconds === 0 ? (
                <p className="text-xs py-3 text-center" style={{ color: "var(--text-muted)" }}>
                  {t(lang, "activity.noPeriodSessions")}
                </p>
              ) : (
                <div className="flex items-end gap-1.5 h-24 pt-2">
                  {stats.buckets.map((b, i) => {
                    const pct =
                      b.seconds > 0
                        ? Math.max(10, Math.round((b.seconds / maxBucketSeconds) * 100))
                        : 3;
                    const showLabel =
                      stats.buckets.length <= 7 || i === 0 || i === stats.buckets.length - 1 || i % 5 === 0;
                    return (
                      <div
                        key={b.key}
                        className="flex-1 flex flex-col items-center gap-1 h-full justify-end min-w-0"
                        title={`${b.label} · ${playedTime(b.seconds, lang)}`}
                      >
                        <div className="w-full flex-1 flex items-end">
                          <div
                            className="w-full rounded-t-md transition-all"
                            style={{
                              height: `${pct}%`,
                              background:
                                b.seconds > 0 ? "var(--accent-gradient)" : "var(--border-subtle)",
                              opacity: b.seconds > 0 ? 1 : 0.4,
                            }}
                          />
                        </div>
                        <span
                          className="text-[9px] font-semibold truncate max-w-full"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {showLabel ? b.label : "\u00A0"}
                        </span>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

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
                          {playedTime(row.seconds, lang)}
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
                      disabled={!libraryIds.has(g.id)}
                      onClick={() => {
                        sounds.confirm();
                        onSelectGame(g.id);
                      }}
                      className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-left cursor-pointer hover:bg-[var(--hover-bg)] transition-colors disabled:opacity-70 disabled:cursor-default"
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
                        {playedTime(g.seconds, lang)}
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
                      disabled={!libraryIds.has(g.id)}
                      onClick={() => {
                        sounds.confirm();
                        onSelectGame(g.id);
                      }}
                      className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-left cursor-pointer hover:bg-[var(--hover-bg)] transition-colors disabled:opacity-70 disabled:cursor-default"
                    >
                      <span className="text-xs font-bold truncate">{g.name}</span>
                      <span
                        className="text-[11px] font-semibold tabular-nums shrink-0"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {formatDate(g.lastPlayed)}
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
