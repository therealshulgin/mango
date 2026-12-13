import { useEffect, useRef, useState } from "react";

/**
 * What Mango finds in each of these folders, by path: nothing yet while it looks, `null` when it
 * could not. One folder at a time, as they often share a disk, the one just added first.
 */
export function useFolderContents<T>(
  dirs: string[],
  inspect: (dir: string) => Promise<T>
): Record<string, T | null> {
  const [contents, setContents] = useState<Record<string, T | null>>({});
  const askedRef = useRef(new Set<string>());
  const waitingRef = useRef<string[]>([]);
  const busyRef = useRef(false);
  const closedRef = useRef(false);

  useEffect(() => {
    closedRef.current = false;
    return () => {
      closedRef.current = true;
    };
  }, []);

  useEffect(() => {
    const added = dirs.filter((dir) => !askedRef.current.has(dir));
    if (added.length === 0) return;
    added.forEach((dir) => askedRef.current.add(dir));
    waitingRef.current.unshift(...added);
    if (busyRef.current) return;
    busyRef.current = true;
    (async () => {
      for (;;) {
        const dir = closedRef.current ? undefined : waitingRef.current.shift();
        if (dir === undefined) break;
        const found = await inspect(dir).catch(() => null);
        setContents((now) => ({ ...now, [dir]: found }));
      }
      busyRef.current = false;
    })();
  }, [dirs, inspect]);

  return contents;
}
