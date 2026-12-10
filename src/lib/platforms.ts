/** Consoles Mango knows, newest first: catalog sections and filters follow this order. */
export const PLATFORMS = ["Switch 2", "Switch", "N64"] as const;

export type Platform = (typeof PLATFORMS)[number];
export type PlatformFilterValue = "all" | Platform;

/** Full console names, for section titles and messages. */
export const PLATFORM_TITLES: Record<Platform, string> = {
  "Switch 2": "Nintendo Switch 2",
  Switch: "Nintendo Switch",
  N64: "Nintendo 64",
};

/** Two-letter cartridge ID of an N64 game code ("NSMP" gives "SM"), the same in every region. */
export function cartridgeId(gameCode?: string | null): string {
  return gameCode && gameCode.length >= 3 ? gameCode.slice(1, 3) : "";
}

/** Counts per filter value ("all" included) for a list of items with a `platform`. */
export function countByPlatform(
  items: { platform: string }[]
): Record<PlatformFilterValue, number> {
  const counts: Record<PlatformFilterValue, number> = {
    all: items.length,
    "Switch 2": 0,
    Switch: 0,
    N64: 0,
  };
  for (const item of items) {
    if ((PLATFORMS as readonly string[]).includes(item.platform)) {
      counts[item.platform as Platform] += 1;
    }
  }
  return counts;
}
