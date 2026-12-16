import type { CompletionStatus, GameEntry } from "../types/mango";

export type StatusFilterValue = "all" | CompletionStatus;

export const COMPLETION_STATUSES: readonly CompletionStatus[] = [
  "backlog",
  "playing",
  "completed",
  "mastered",
] as const;

export const STATUS_FILTER_ORDER: readonly StatusFilterValue[] = [
  "all",
  "backlog",
  "playing",
  "completed",
  "mastered",
] as const;

export const STATUS_COLORS: Record<CompletionStatus, string> = {
  backlog: "#94A3B8",
  playing: "#38BDF8",
  completed: "#22C55E",
  mastered: "#FBBF24",
};

export function normalizeCompletionStatus(
  raw: string | null | undefined
): CompletionStatus | null {
  if (!raw) return null;
  const v = raw.trim().toLowerCase();
  return (COMPLETION_STATUSES as readonly string[]).includes(v)
    ? (v as CompletionStatus)
    : null;
}

export function nextStatusFilter(current: StatusFilterValue): StatusFilterValue {
  const idx = STATUS_FILTER_ORDER.indexOf(current);
  return STATUS_FILTER_ORDER[(idx + 1) % STATUS_FILTER_ORDER.length];
}

/** Picks a random index in `[0, length)` distinct from `currentIdx` whenever `length > 1`. */
export function pickRandomIndex(
  length: number,
  currentIdx: number,
  rng: () => number = Math.random
): number {
  if (length <= 0) return -1;
  if (length === 1) return 0;
  const raw = Math.floor(Math.max(0, Math.min(0.9999999, rng())) * (length - 1));
  return raw >= currentIdx && currentIdx >= 0 && currentIdx < length ? raw + 1 : raw;
}

export function hasAnyCompletionStatus(games: GameEntry[]): boolean {
  return games.some((g) => Boolean(normalizeCompletionStatus(g.completion_status)));
}
