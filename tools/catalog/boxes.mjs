// The boxes libretro has for the consoles Mango emulates, which Mango matches with the player's
// games: one list per console in src-tauri/src/artwork, a line per box, "console<tab>name".
//
// A GameCube disc carries its code, not its name: its list also gives the codes of each game, and the
// games that have no box ("<tab>name<tab>codes"), named as Redump does.

import fs from "node:fs";

const LISTS = [
  ["n64-boxes.txt", [["N64", "Nintendo_-_Nintendo_64"], ["64DD", "Nintendo_-_Nintendo_64DD"]]],
  ["snes-boxes.txt", [["SNES", "Nintendo_-_Super_Nintendo_Entertainment_System"]]],
  ["nes-boxes.txt", [["NES", "Nintendo_-_Nintendo_Entertainment_System"]]],
  ["gamecube-boxes.txt", [["GC", "Nintendo_-_GameCube"]]],
  ["wii-boxes.txt", [["Wii", "Nintendo_-_Wii"]]],
  ["wiiu-boxes.txt", [["WiiU", "Nintendo_-_Wii_U"]]],
];
const GAMECUBE_NAMES = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/redump/Nintendo%20-%20GameCube.dat";
const WII_NAMES = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/redump/Nintendo%20-%20Wii.dat";

/** Every list, or those named (`nes`, `snes`...): one console's added without the others' moving. A name
 * that is no list's is said, never passed over. */
export async function boxes(write, only = []) {
  const known = LISTS.map(([name]) => name.replace(/-boxes\.txt$/, ""));
  const asked = only.map((name) => name.toLowerCase());
  const unknown = asked.filter((name) => !known.includes(name));
  if (unknown.length) throw new Error(`no such list: ${unknown.join(", ")} (lists: ${known.join(", ")})`);
  for (const [name, collections] of LISTS) {
    if (asked.length && !asked.includes(name.replace(/-boxes\.txt$/, ""))) continue;
    await boxList(new URL(`../../src-tauri/src/artwork/${name}`, import.meta.url), collections, write);
  }
}

async function boxList(file, collections, write) {
  let lines = [];
  for (const [kind, repo] of collections) {
    const answer = await fetch(`https://api.github.com/repos/libretro-thumbnails/${repo}/git/trees/master?recursive=1`);
    if (!answer.ok) throw new Error(`${repo}: ${answer.status} ${answer.statusText}`);
    const tree = await answer.json();
    if (tree.truncated) throw new Error(`${repo}: the list was cut short`);
    const all = tree.tree
      .map((entry) => /^Named_Boxarts\/(.+)\.png$/.exec(entry.path)?.[1])
      .filter(Boolean)
      .sort();
    // The NES collection also names its boxes as TOSEC does, hacks and bad dumps included ("(1988-12-10)(Maker)(JP)",
    // "[h]"): Mango finds a game's box by its No-Intro name, and a hack's by the game it changes
    const names = kind === "NES" ? all.filter((name) => !name.includes("[") && !/\(\d{4}(-\d\d){0,2}\)\(/.test(name)) : all;
    console.log(`${kind}: ${names.length} boxes${names.length < all.length ? ` of ${all.length}` : ""}`);
    lines.push(
      ...(kind === "GC"
        ? await withCodes(names, "GC", GAMECUBE_NAMES, /serial "DL-DOL-([A-Z0-9]{4})(?:-(\d))?/)
        : kind === "Wii"
          ? await withCodes(names, "Wii", WII_NAMES, /serial "RVL-([A-Z0-9]{4})(?:-(\d))?/)
          : names.map((name) => `${kind}\t${name}`))
    );
  }
  const before = fs.existsSync(file) ? fs.readFileSync(file, "utf8").split(/\r?\n/).filter(Boolean) : [];
  const added = lines.filter((l) => !before.includes(l)).length;
  const gone = before.filter((l) => !lines.includes(l)).length;
  console.log(`${added} new, ${gone} gone`);
  if (write && (added || gone)) fs.writeFileSync(file, lines.join("\n") + "\n");
}

/** libretro's file name for a game: some characters cannot be in one. */
const fileName = (name) => name.replace(/[&*/:`<>?\\|"]/g, "_");

async function withCodes(boxes, kind, datUrl, serialRe) {
  const answer = await fetch(datUrl);
  if (!answer.ok) throw new Error(`${kind} names: ${answer.status} ${answer.statusText}`);
  const text = await answer.text();
  // Each disc by its code: "DL-DOL-GZ2P-EUR" (GC) or "RVL-RMGE-USA" (Wii)
  const byCode = new Map();
  for (const [, game] of text.matchAll(/^game \(\r?\n([\s\S]*?)^\)/gm)) {
    const name = /name "([^"]*)"/.exec(game)?.[1];
    const [, code, disc] = serialRe.exec(game) ?? [];
    if (!name || !code || (disc ?? "0") !== "0") continue;
    byCode.set(code, [...(byCode.get(code) ?? []), name]);
  }
  // Hacks, and prototypes by their label, say nothing of a player's disc
  const kept = boxes.filter((name) => !/\[|\bv\d+\.\d\d\b/.test(name));
  const known = new Set(kept);
  const codes = new Map();
  for (const [code, names] of byCode) {
    // Of a disc's revisions, the first one, unless only another has its box
    const plain = [...names].sort((a, b) => a.length - b.length);
    const name = plain.find((n) => known.has(fileName(n))) ?? plain[0];
    codes.set(name, [...(codes.get(name) ?? []), code]);
  }
  const listed = new Map([...codes].map(([name, list]) => [fileName(name), [name, list.sort().join(" ")]]));
  const withBox = kept.map((box) => [kind, ...(listed.get(box) ?? [box])].join("\t"));
  const without = [...listed].filter(([box]) => !known.has(box)).map(([, entry]) => ["", ...entry].join("\t"));
  console.log(`${kind}: ${byCode.size} codes, ${without.length} games without a box under their name`);
  return [...withBox, ...without.sort()];
}
