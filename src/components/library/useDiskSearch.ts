import { useEffect, useRef, useState } from "react";
import { api, isWithin } from "../../lib/api";
import type { Platform } from "../../lib/platforms";
import type { DumpFolder } from "../../types/mango";
import { useFolderChoices } from "../setup/useFolderChoices";

/** The games of a console in a folder, of those its emulator plays. */
function gamesOf(folder: DumpFolder, platform: Platform): number {
  switch (platform) {
    case "N64":
      return folder.n64_roms;
    case "SNES":
      return folder.snes_roms ?? 0;
    case "GameCube":
      return folder.gamecube ?? 0;
    case "Wii":
      return folder.wii ?? 0;
    case "Wii U":
      return folder.wiiu ?? 0;
    case "Switch":
      return (folder.packages ?? 0) + (folder.extracted ?? 0);
    case "Switch 2":
      return (folder.nup ?? 0) + (folder.extracted ?? 0);
    default:
      return 0;
  }
}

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
