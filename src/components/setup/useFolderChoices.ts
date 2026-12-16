import { useCallback, useMemo, useState } from "react";
import { samePath } from "../../lib/api";

export interface FolderChoice<T> {
  path: string;
  on: boolean;
  /** What it holds; null while Mango looks. */
  found: T | null;
}

/** The folders of a setup screen, found by Mango or picked by the player, each kept or not. */
export function useFolderChoices<T extends { path: string }>() {
  const [rows, setRows] = useState<FolderChoice<T>[]>([]);

  /** Found by Mango: kept unless the player turns them down. One already listed is left as it is. */
  const addFound = useCallback(
    (found: T[], listed?: (candidate: string, existing: string) => boolean) => {
      const matches = listed ?? samePath;
      setRows((prev) => [
        ...prev,
        ...found
          .filter((f) => !prev.some((r) => matches(f.path, r.path)))
          .map((f) => ({ path: f.path, on: true, found: f })),
      ]);
    },
    []
  );

  /** Picked by the player: kept from now on, even turned down before, then looked into. */
  const addPicked = useCallback(
    async (path: string, inspect: (path: string) => Promise<T>) => {
      setRows((prev) => [
        ...prev.filter((r) => !samePath(r.path, path)),
        { path, on: true, found: null },
      ]);
      const found = await inspect(path);
      setRows((prev) => prev.map((r) => (r.path === path ? { ...r, found } : r)));
    },
    []
  );

  const toggle = useCallback((path: string) => {
    setRows((prev) => prev.map((r) => (r.path === path ? { ...r, on: !r.on } : r)));
  }, []);

  const kept = useMemo(() => rows.filter((r) => r.on), [rows]);

  return { rows, kept, addFound, addPicked, toggle };
}
