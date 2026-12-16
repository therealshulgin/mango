import type { GameCollection } from "../types/mango";

export const COLLECTION_COLORS = [
  "#FF6B4A",
  "#E60012",
  "#F59E0B",
  "#10B981",
  "#00A9E0",
  "#3B82F6",
  "#8B5CF6",
  "#EC4899",
] as const;

export function makeCollectionId(name: string, existing: readonly GameCollection[]): string {
  const base =
    name
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 32) || "group";
  let candidate = `col-${base}`;
  let suffix = 2;
  const taken = new Set(existing.map((c) => c.id));
  while (taken.has(candidate)) {
    candidate = `col-${base}-${suffix++}`;
  }
  return candidate;
}

export function sanitizeCollectionColor(color?: string | null): string {
  return color && /^#[0-9a-fA-F]{6}$/.test(color) ? color : COLLECTION_COLORS[0];
}

export function createCollection(
  existing: readonly GameCollection[],
  rawName: string,
  color: string = COLLECTION_COLORS[0]
): GameCollection[] {
  const name = rawName.trim().slice(0, 40);
  if (!name) return [...existing];
  const next: GameCollection = {
    id: makeCollectionId(name, existing),
    name,
    color: sanitizeCollectionColor(color),
    game_ids: [],
  };
  return [...existing, next];
}

export function renameCollection(
  existing: readonly GameCollection[],
  collectionId: string,
  rawName: string,
  color?: string
): GameCollection[] {
  const name = rawName.trim().slice(0, 40);
  if (!name) return [...existing];
  return existing.map((c) =>
    c.id === collectionId
      ? {
          ...c,
          name,
          color: color && /^#[0-9a-fA-F]{6}$/.test(color) ? color : sanitizeCollectionColor(c.color),
        }
      : c
  );
}

export function deleteCollection(
  existing: readonly GameCollection[],
  collectionId: string
): GameCollection[] {
  return existing.filter((c) => c.id !== collectionId);
}

export function moveCollection(
  existing: readonly GameCollection[],
  collectionId: string,
  delta: -1 | 1
): GameCollection[] {
  const idx = existing.findIndex((c) => c.id === collectionId);
  const target = idx + delta;
  if (idx < 0 || target < 0 || target >= existing.length) return [...existing];
  const next = [...existing];
  const [moved] = next.splice(idx, 1);
  next.splice(target, 0, moved);
  return next;
}

export function toggleGameInCollection(
  existing: readonly GameCollection[],
  collectionId: string,
  gameId: string
): GameCollection[] {
  return existing.map((c) => {
    if (c.id !== collectionId) return c;
    const has = c.game_ids.includes(gameId);
    return {
      ...c,
      game_ids: has
        ? c.game_ids.filter((id) => id !== gameId)
        : [...c.game_ids, gameId],
    };
  });
}

export function collectionsOfGame(
  collections: readonly GameCollection[],
  gameId: string
): GameCollection[] {
  return collections.filter((c) => c.game_ids.includes(gameId));
}
