import { useEffect, useRef, useState } from "react";
import { api, isWithin } from "../../lib/api";
import { gamesOf } from "../../lib/dumps";
import type { Platform } from "../../lib/platforms";
import type { DumpFolder } from "../../types/mango";
import { useFolderChoices } from "../setup/useFolderChoices";

export { gamesOf };

/** Looks for the games of a console on the disks, outside the dump folders already kept. */
export function useDiskSearch(platform: Platform, dumpDirs: string[]) {
  const [state, setState] = useState<"idle" | "searching" | "over">("idle");
  const { rows, kept, addFound, toggle } = useFolderChoices<DumpFolder>();
  // Disks asleep take their time: the player may be on another console by then
  const left = useRef(false);
  useEffect(() => {
    left.current = false;
    return () => {
      left.current = true;
    };
  }, []);

  const search = async () => {
    setState("searching");
    const found = await api.discoverDumpFolders().catch(() => []);
    if (left.current) return;
    addFound(
      found.filter((f) => gamesOf(f, platform) > 0 && !dumpDirs.some((dir) => isWithin(f.path, dir)))
    );
    setState("over");
  };

  return { state, search, rows, kept, toggle };
}
