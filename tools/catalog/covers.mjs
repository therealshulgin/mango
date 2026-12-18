// The cover of a game: the one its other projects already have, else the square one of the
// Nintendo eShop, or for the older consoles the original box from the libretro collection.

import fs from "node:fs";
import { normalized } from "./entries.mjs";

const HEADERS = { "User-Agent": "mango-catalog" };
const BOXES = {
  N64: "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Nintendo_64/master/Named_Boxarts",
  SNES: "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Super_Nintendo_Entertainment_System/master/Named_Boxarts",
  NES: "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Nintendo_Entertainment_System/master/Named_Boxarts",
  GameCube: "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_GameCube/master/Named_Boxarts",
  "Wii U": "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Wii_U/master/Named_Boxarts",
  Wii: "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Wii/master/Named_Boxarts",
};

async function eshopCover(name, platform) {
  const title = name.replace(/\([^)]*\)/g, " ").replace(/[:\s]+/g, " ").trim();
  const query = new URLSearchParams({ q: title, wt: "json", rows: "14", fq: "type:GAME" });
  const answer = await fetch(`https://search.nintendo-europe.com/en/select?${query}`, {
    headers: HEADERS,
    signal: AbortSignal.timeout(20_000),
  });
  if (!answer.ok) return null;
  const wanted = normalized(title);
  const found = ((await answer.json()).response?.docs ?? [])
    // The very title, never a game that only looks like it
    .filter((game) => normalized(game.title ?? "") === wanted && game.image_url_sq_s)
    .sort((a, b) => nearness(b, platform) - nearness(a, platform))[0];
  return found ? found.image_url_sq_s.replace(/^\/\//, "https://") : null;
}

/** The page of the very console first, then of the other Switch, then of an older console. */
function nearness(game, platform) {
  const systems = (game.system_type ?? []).join(",").toLowerCase();
  const [own, other] = platform === "Switch 2" ? [/switch2/, /switch(?!2)/] : [/switch(?!2)/, /switch2/];
  return own.test(systems) ? 2 : other.test(systems) ? 1 : 0;
}

/** No-Intro's way of writing a title: "Legend of Zelda, The - Majora's Mask". */
function noIntro(name) {
  const [first, ...rest] = name.replace(/:\s*/g, " - ").split(" - ");
  const moved = first.replace(/^(The|A|An) (.+)$/, "$2, $1");
  return [moved, ...rest].join(" - ").replace(/[&*/:`<>?\\|"]/g, "_");
}

/** The Wii U's boxes also say their languages, "(USA, Asia) (En,Fr,Es)": the list Mango has of them tells. */
function listedBox(name, platform) {
  if (platform !== "Wii U") return null;
  const list = fs.readFileSync(new URL("../../src-tauri/src/artwork/wiiu-boxes.txt", import.meta.url), "utf8");
  const boxes = list.split(/\r?\n/).map((line) => line.split("\t")[1]).filter(Boolean);
  const same = boxes.filter((box) => normalized(box.split(" (")[0]) === normalized(noIntro(name)));
  const found = ["(USA", "(Europe", "(Japan"].map((region) => same.find((box) => box.includes(region))).find(Boolean) ?? same[0];
  return found ? `${BOXES[platform]}/${encodeURIComponent(`${found}.png`)}` : null;
}

async function originalBox(name, platform) {
  const listed = listedBox(name, platform);
  if (listed) return listed;
  for (const region of ["USA", "USA, Europe", "World", "Europe", "Japan"]) {
    const url = `${BOXES[platform]}/${encodeURIComponent(`${noIntro(name)} (${region}).png`)}`;
    const answer = await fetch(url, { method: "HEAD", headers: HEADERS, signal: AbortSignal.timeout(20_000) });
    if (answer.ok) return url;
  }
  return null;
}

/** The `cover_url` of a new entry, or null: it can then be set by hand, https only. */
export async function coverFor(name, platform, items) {
  const same = items.find((i) => i.cover_url && i.platform === platform && normalized(i.name) === normalized(name));
  if (same) return same.cover_url;
  return (BOXES[platform] ? originalBox(name, platform) : eshopCover(name, platform)).catch(() => null);
}
