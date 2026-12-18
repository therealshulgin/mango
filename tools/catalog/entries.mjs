// catalog.json itself: read, completed, and written back with the date that makes it the newest.

import fs from "node:fs";

const FILE = new URL("../../catalog.json", import.meta.url);

// Mango 0.7.0 and older read `items` alone, and know four consoles; 0.7.5 and 0.7.6 read `more_items` too,
// and know these two more. Each would show a project of a console it does not know.
const FIRST = ["Switch", "Switch 2", "N64", "SNES"];
const LATER = ["Wii U", "GameCube"];
// Mango 0.8.1 reads `items` and `more_items`, and could not set up a project whose setup came after it
// (FaceShip's): those, and the projects of the consoles 0.7.5 did not know (the Wii, the NES), are in a
// third list, `newer_items`. A Wii project 0.8.1 could set up is left to 0.8.2 and later all the same: no
// list is read by 0.8.1 and not by 0.7.5.
const SET_UP_BY_081 = ["snesrecomp", "dkc", "fzerorecomp", "sdl2", "phasedistorter", "nookery", "melee-pc", "paper-cut", "wind-waker-hd", "nsmbu", "dkr-r"];
const isNewer = (item) => (Boolean(item.setup) && !SET_UP_BY_081.includes(item.setup)) || ![...FIRST, ...LATER].includes(item.platform);

export function load() {
  const { more_items: later = [], newer_items: newer = [], ...catalog } = JSON.parse(fs.readFileSync(FILE, "utf8"));
  return { ...catalog, items: [...catalog.items, ...later, ...newer] };
}

/** Mango takes the most recent list between this file once published and the one it was built with. */
export function save({ items, ...catalog }) {
  const isLater = (item) => LATER.includes(item.platform);
  const updated_at = new Date().toISOString().replace(/\.\d+Z$/, "Z");
  const older = items.filter((i) => !isNewer(i));
  const lists = { items: older.filter((i) => !isLater(i)), more_items: older.filter(isLater), newer_items: items.filter(isNewer) };
  fs.writeFileSync(FILE, JSON.stringify({ ...catalog, updated_at, ...lists }, null, 2) + "\n");
}

/** Letters and digits alone, accents and case aside: how Mango tells two games apart. */
export const normalized = (text) =>
  text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/\([^)]*\)/g, " ")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "");

const PLATFORMS = {
  switch: "Switch", switch2: "Switch 2", n64: "N64", snes: "SNES", nes: "NES", wiiu: "Wii U", gamecube: "GameCube", gc: "GameCube", wii: "Wii",
};
/** The console of a project in a list, "Switch 2" or "switch2"; undefined for any other. */
export const platformOf = (project) =>
  PLATFORMS[(project.platform ?? project.origin ?? "").toLowerCase().replace(/\s+/g, "")];

const address = (repo) => repo.replace(/^forgejo:/, "").toLowerCase();
export const sameRepo = (a, b) => address(a) === address(b);

/** The projects of the same game on the same console, which share one tile. */
export const versionsOf = (item, items) =>
  items.filter((i) => i.platform === item.platform && normalized(i.name) === normalized(item.name));

// The order of the file is the one players see, and the first stable version of a game is the one
// Mango recommends: the most downloaded first, the Switches, then the N64, the SNES, the Wii U, the
// GameCube, the Wii and the NES.

const RANK = { N64: 1, SNES: 2, "Wii U": 3, GameCube: 4, Wii: 5, NES: 6 };
const rank = (item) => RANK[item.platform] ?? 0;

/** How many times each project was downloaded, from a list that knows. */
export function downloadsIn(list) {
  const counts = new Map(list.filter((p) => p.repo && p.downloads > 0).map((p) => [address(p.repo), p.downloads]));
  return (item) => counts.get(address(item.repo));
}

/** Adds an entry in front of the first project of its console that is less downloaded. */
export function place(entry, items, downloads) {
  const count = downloads(entry) ?? 0;
  const next = items.findIndex((i) => i.platform === entry.platform && downloads(i) < count);
  const last = items.findLastIndex((i) => i.platform === entry.platform);
  items.splice(next >= 0 ? next : last >= 0 ? last + 1 : items.length, 0, entry);
}

/** The projects in today's order. One the list does not know keeps its place. */
export function ordered(items, downloads) {
  const known = items
    .filter(downloads)
    .sort((a, b) => rank(a) - rank(b) || downloads(b) - downloads(a));
  return items.map((item) => (downloads(item) ? known.shift() : item));
}

const GENRES = {
  rpg: ["RPG", "RPG"], platformer: ["Plateforme", "Platformer"], adventure: ["Aventure", "Adventure"],
  action: ["Action", "Action"], puzzle: ["Réflexion", "Puzzle"], racing: ["Course", "Racing"],
  sports: ["Sport", "Sports"], shooter: ["Tir", "Shooter"], fighting: ["Combat", "Fighting"],
};
// What a project adds, the most telling first: names in a list, then French and English tags
const FEATURES = [
  [["ray tracing"], "Ray Tracing", "Ray Tracing"],
  [["hdr"], "HDR", "HDR"],
  [["4k", "4k shadows"], "4K", "4K"],
  [["120fps", "120 fps"], "120 FPS", "120 FPS"],
  [["high fps"], "Haut FPS", "High FPS"],
  [["60 fps"], "60 FPS", "60 FPS"],
  [["ultrawide"], "Ultrawide", "Ultrawide"],
  [["dlss", "dlss support"], "DLSS", "DLSS"],
  [["framegen"], "Frame Gen", "Frame Gen"],
  [["upscaling", "fsr"], "Upscaling", "Upscaling"],
  [["online"], "En ligne", "Online"],
  [["multiplayer", "lan"], "Multijoueur", "Multiplayer"],
  [["local co-op"], "Coop locale", "Local co-op"],
  [["mods", "mod support"], "Mods", "Mods"],
  [["widescreen"], "Écran large", "Widescreen"],
  [["gyro"], "Gyroscope", "Gyro"],
  [["achievements"], "Succès", "Achievements"],
  [["fan translation"], "Traduction fan", "Fan translation"],
];
const COLORS = {
  N64: ["#E4000F", "#00953A", "#0050B5", "#FFC20E", "#22C58B", "#38BDF8", "#F97316", "#A78BFA", "#F472B6", "#14B8A6"],
  other: ["#22C58B", "#F59E0B", "#38BDF8", "#0EA5E9", "#EF4444", "#E11D48", "#FB7185", "#84CC16", "#60A5FA", "#34D399",
    "#818CF8", "#FBBF24", "#06B6D4", "#10B981", "#F472B6", "#A78BFA", "#F97316", "#14B8A6"],
};

const cleaned = (text) => text.replace(/[’‘]/g, "'").replace(/\bPokemon\b/g, "Pokémon").replace(/\s+/g, " ").trim();

/** A Windows folder name no other project has, without case or accents: they would be confusing. */
function folderFor(game, project, items) {
  const safe = (text) =>
    text.replace(/[<>:"/\\|?*\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim().replace(/[. ]+$/, "").slice(0, 100);
  const key = (folder) => folder.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
  const taken = new Set(items.map((i) => key(i.default_folder_name)));
  const shared = items.some((i) => normalized(i.name) === normalized(game));
  let folder = shared ? safe(`${game} - ${project}`) : safe(game);
  if (taken.has(key(folder))) folder = safe(`${game} - ${project}`);
  for (let n = 2; taken.has(key(folder)); n++) folder = safe(`${game} - ${project} ${n}`);
  return folder;
}

/** The catalog entry of a project from a list, without its cover. */
export function entryFor(project, items) {
  const platform = platformOf(project);
  // Written as the game's other projects write it, so that they share one tile, and of its genre
  const same = items.filter((i) => normalized(i.name) === normalized(project.game));
  const name = same.length > 0 ? same[0].name.replace(/\s*\([^)]*\)$/, "") : cleaned(project.game);
  const forge = project.repo.split("/").length === 3;
  const tags = new Set((project.tags ?? []).map((t) => t.toLowerCase()));
  const genre = Object.values(GENRES).find(([fr]) => same.some((i) => i.tags.includes(fr))) ?? GENRES[project.genre];
  const features = FEATURES.filter(([names]) => names.some((n) => tags.has(n))).slice(0, genre ? 3 : 4);
  const colors = COLORS[platform] ?? COLORS.other;
  const hash = [...project.id].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);
  const codes = items.find((i) => i.platform === platform && i.n64_ids && normalized(i.name) === normalized(name));
  return {
    id: project.id,
    name,
    project_name: cleaned(project.name),
    platform,
    description: "",
    repo: forge ? `forgejo:${project.repo}` : project.repo,
    website: `https://${forge ? "" : "github.com/"}${project.repo}`,
    adapter: "recomp_manifest",
    default_folder_name: folderFor(name, cleaned(project.name), items),
    accent_color: colors[hash % colors.length],
    tags: [genre?.[0], ...features.map((f) => f[1])].filter(Boolean),
    tags_en: [genre?.[1], ...features.map((f) => f[2])].filter(Boolean),
    ...(codes ? { n64_ids: codes.n64_ids } : {}),
  };
}
