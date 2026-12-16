import type { GameEntry, PlaySession } from "../types/mango";

export type ActivityPeriod = "7d" | "30d" | "all";

export interface PlatformActivity {
  platform: string;
  seconds: number;
  count: number;
  share: number;
}

export interface ActivityBucket {
  key: string;
  label: string;
  seconds: number;
}

export interface ActivityGameRow {
  id: string;
  name: string;
  seconds: number;
  lastPlayed?: string | null;
}

export interface ActivityStats {
  totalSeconds: number;
  totalGames: number;
  playedGames: number;
  favoriteCount: number;
  recompCount: number;
  emulatedCount: number;
  byPlatform: PlatformActivity[];
  topGames: GameEntry[];
  recentGames: GameEntry[];
}

export interface PeriodActivityStats {
  totalSeconds: number;
  totalGames: number;
  playedGames: number;
  favoriteCount: number;
  recompCount: number;
  emulatedCount: number;
  sessionCount: number;
  byPlatform: PlatformActivity[];
  topGames: ActivityGameRow[];
  recentGames: ActivityGameRow[];
  buckets: ActivityBucket[];
}

/** Computes 100% local Switch/3DS-style Activity Log metrics from library entries. */
export function computeActivityStats(games: readonly GameEntry[]): ActivityStats {
  const active = games.filter((g) => !g.hidden);
  let totalSeconds = 0;
  let playedGames = 0;
  let favoriteCount = 0;
  let emulatedCount = 0;

  const platformMap = new Map<string, { seconds: number; count: number }>();

  for (const g of active) {
    totalSeconds += g.playtime_seconds;
    if (g.playtime_seconds > 0 || g.last_played) playedGames += 1;
    if (g.favorite) favoriteCount += 1;
    if (g.adapter === "emulated") emulatedCount += 1;

    const bucket = platformMap.get(g.platform) ?? { seconds: 0, count: 0 };
    bucket.seconds += g.playtime_seconds;
    bucket.count += 1;
    platformMap.set(g.platform, bucket);
  }

  const byPlatform: PlatformActivity[] = [...platformMap.entries()]
    .map(([platform, { seconds, count }]) => ({
      platform,
      seconds,
      count,
      share:
        totalSeconds > 0
          ? seconds / totalSeconds
          : active.length > 0
            ? count / active.length
            : 0,
    }))
    .sort((a, b) => b.seconds - a.seconds || b.count - a.count || a.platform.localeCompare(b.platform));

  const topGames = [...active]
    .filter((g) => g.playtime_seconds > 0)
    .sort((a, b) => b.playtime_seconds - a.playtime_seconds || a.name.localeCompare(b.name))
    .slice(0, 6);

  const recentGames = [...active]
    .filter((g) => Boolean(g.last_played))
    .sort((a, b) => (b.last_played ?? "").localeCompare(a.last_played ?? ""))
    .slice(0, 6);

  return {
    totalSeconds,
    totalGames: active.length,
    playedGames,
    favoriteCount,
    recompCount: active.length - emulatedCount,
    emulatedCount,
    byPlatform,
    topGames,
    recentGames,
  };
}

function localDayKey(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

function localMonthKey(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  return `${y}-${m}`;
}

/**
 * Computes Activity Log metrics for `period` (`7d`, `30d`, or `all`), combining `library`
 * historical totals with 100% local `sessions.json` entries for daily/monthly 3DS-style charts.
 */
export function computePeriodActivity(
  games: readonly GameEntry[],
  sessions: readonly PlaySession[],
  period: ActivityPeriod,
  locale: "fr" | "en" = "fr",
  now: Date = new Date()
): PeriodActivityStats {
  const base = computeActivityStats(games);
  const loc = locale === "en" ? "en-US" : "fr-FR";
  const activeGames = games.filter((g) => !g.hidden);
  const activeIds = new Set(activeGames.map((g) => g.id));
  const activeNames = new Map(activeGames.map((g) => [g.id, g.name]));
  // Exclusive upper bound at local next midnight so future clock-skewed sessions are excluded
  const endOfTodayMs = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate() + 1
  ).getTime();

  const validSessions = sessions.filter((s) => {
    if (!activeIds.has(s.game_id)) return false;
    if (!Number.isFinite(s.duration_seconds) || s.duration_seconds <= 0) return false;
    const d = new Date(s.ended_at || s.started_at);
    const ms = d.getTime();
    return !Number.isNaN(ms) && ms < endOfTodayMs;
  });

  if (period === "all") {
    // Build 6 monthly buckets from recorded sessions (trailing 6 calendar months)
    const monthTotals = new Map<string, number>();
    for (const s of validSessions) {
      const d = new Date(s.ended_at || s.started_at);
      const k = localMonthKey(d);
      monthTotals.set(k, (monthTotals.get(k) ?? 0) + s.duration_seconds);
    }
    const buckets: ActivityBucket[] = [];
    for (let i = 5; i >= 0; i--) {
      const d = new Date(now.getFullYear(), now.getMonth() - i, 1);
      const key = localMonthKey(d);
      buckets.push({
        key,
        label: d.toLocaleDateString(loc, { month: "short" }),
        seconds: monthTotals.get(key) ?? 0,
      });
    }
    return {
      totalSeconds: base.totalSeconds,
      totalGames: base.totalGames,
      playedGames: base.playedGames,
      favoriteCount: base.favoriteCount,
      recompCount: base.recompCount,
      emulatedCount: base.emulatedCount,
      sessionCount: validSessions.length,
      byPlatform: base.byPlatform,
      topGames: base.topGames.map((g) => ({
        id: g.id,
        name: g.name,
        seconds: g.playtime_seconds,
        lastPlayed: g.last_played,
      })),
      recentGames: base.recentGames.map((g) => ({
        id: g.id,
        name: g.name,
        seconds: g.playtime_seconds,
        lastPlayed: g.last_played,
      })),
      buckets,
    };
  }

  const days = period === "7d" ? 7 : 30;
  // Calendar-local midnight math (DST-safe across 23h spring-forward and 25h fall-back days)
  const cutoff = new Date(now.getFullYear(), now.getMonth(), now.getDate() - (days - 1));

  const dayTotals = new Map<string, number>();
  const platformMap = new Map<string, { seconds: number; games: Set<string> }>();
  const byGame = new Map<string, { id: string; name: string; seconds: number; lastPlayed: string }>();
  const filteredSessions: PlaySession[] = [];
  let totalSeconds = 0;

  for (const s of validSessions) {
    const d = new Date(s.ended_at || s.started_at);
    if (d.getTime() < cutoff.getTime()) continue;
    filteredSessions.push(s);
    totalSeconds += s.duration_seconds;
    const dk = localDayKey(d);
    dayTotals.set(dk, (dayTotals.get(dk) ?? 0) + s.duration_seconds);

    const pEntry = platformMap.get(s.platform) ?? { seconds: 0, games: new Set<string>() };
    pEntry.seconds += s.duration_seconds;
    pEntry.games.add(s.game_id);
    platformMap.set(s.platform, pEntry);

    const gEntry = byGame.get(s.game_id) ?? {
      id: s.game_id,
      name: activeNames.get(s.game_id) ?? s.game_name,
      seconds: 0,
      lastPlayed: s.ended_at || s.started_at,
    };
    gEntry.seconds += s.duration_seconds;
    const stamp = s.ended_at || s.started_at;
    if (stamp > gEntry.lastPlayed) gEntry.lastPlayed = stamp;
    byGame.set(s.game_id, gEntry);
  }

  const buckets: ActivityBucket[] = [];
  for (let i = days - 1; i >= 0; i--) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i);
    const key = localDayKey(d);
    const label =
      days === 7
        ? d.toLocaleDateString(loc, { weekday: "short" })
        : d.toLocaleDateString(loc, { day: "numeric", month: "short" });
    buckets.push({
      key,
      label,
      seconds: dayTotals.get(key) ?? 0,
    });
  }

  const byPlatform: PlatformActivity[] = [...platformMap.entries()]
    .map(([platform, { seconds, games: gSet }]) => ({
      platform,
      seconds,
      count: gSet.size,
      share: totalSeconds > 0 ? seconds / totalSeconds : 0,
    }))
    .sort((a, b) => b.seconds - a.seconds || b.count - a.count || a.platform.localeCompare(b.platform));

  const topGames: ActivityGameRow[] = [...byGame.values()]
    .sort((a, b) => b.seconds - a.seconds || a.name.localeCompare(b.name))
    .slice(0, 6);

  const recentGames: ActivityGameRow[] = [...byGame.values()]
    .sort((a, b) => b.lastPlayed.localeCompare(a.lastPlayed))
    .slice(0, 6);

  return {
    totalSeconds,
    totalGames: base.totalGames,
    playedGames: byGame.size,
    favoriteCount: base.favoriteCount,
    recompCount: base.recompCount,
    emulatedCount: base.emulatedCount,
    sessionCount: filteredSessions.length,
    byPlatform,
    topGames,
    recentGames,
    buckets,
  };
}
