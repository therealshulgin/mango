import type { GameEntry } from "../types/mango";

export interface PlatformActivity {
  platform: string;
  seconds: number;
  count: number;
  share: number;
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
