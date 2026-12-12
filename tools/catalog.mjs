// Keeps catalog.json up to date. See catalog/README.md beside this file.
//
//   node tools/catalog.mjs check [id...]             projects gone, or that Mango can no longer install
//   node tools/catalog.mjs new <list> [--write]      projects of a list (address or file) not here yet
//                      [--only id,id] [--skip id,id]
//   node tools/catalog.mjs order <list> [--write]    the most downloaded first, as players see them
//   node tools/catalog.mjs recommend <id> [--write]  puts this version of its game forward
//                                         [--off]    ... or no longer
//   node tools/catalog.mjs linux [id...] [--write]   projects that have a Linux build, or no longer
//   node tools/catalog.mjs codes <folder> [--write]  N64 cartridge IDs, read in ROM headers
//   node tools/catalog.mjs boxes [--write]           libretro's N64 and 64DD boxes, for emulated games
//
// Node 18 or later, nothing to install. Without --write, nothing is changed.

import fs from "node:fs";
import path from "node:path";
import { coverFor } from "./catalog/covers.mjs";
import { downloadsIn, entryFor, load, normalized, ordered, place, platformOf, sameRepo, save, versionsOf } from "./catalog/entries.mjs";
import { probe } from "./catalog/projects.mjs";

const [command, ...rest] = process.argv.slice(2);
const args = rest.filter((a, i) => !a.startsWith("--") && !["--only", "--skip"].includes(rest[i - 1]));
const write = rest.includes("--write");
const ids = (flag) => (rest.includes(flag) ? rest[rest.indexOf(flag) + 1].split(",") : []);

/** Runs `work` on every item, a few at a time, and keeps their order. */
async function each(items, work) {
  const results = new Array(items.length);
  let next = 0;
  let done = 0;
  const worker = async () => {
    while (next < items.length) {
      const i = next++;
      results[i] = await work(items[i]);
      process.stderr.write(`\r${++done}/${items.length}`);
    }
  };
  await Promise.all([1, 2, 3, 4].map(worker));
  process.stderr.write("\r\x1b[K");
  return results;
}

/** The projects with these `id`s, or all of them. */
function chosen(listed, only) {
  only.filter((id) => !listed.some((i) => i.id === id)).forEach((id) => console.log(`${"not listed".padEnd(18)} ${id}`));
  return listed.filter((i) => only.length === 0 || only.includes(i.id));
}

async function check(only) {
  const items = chosen(load().items, only);
  const probes = await each(items, (item) => probe(item.repo));
  const tally = {};
  probes.forEach((found, i) => {
    tally[found.outcome] = (tally[found.outcome] ?? 0) + 1;
    if (found.outcome !== "ok") console.log(`${found.outcome.padEnd(18)} ${items[i].id}  ${items[i].repo}  ${found.error ?? ""}`);
    if (found.moved) console.log(`${"moved".padEnd(18)} ${items[i].id}  ${items[i].repo} -> ${found.moved}`);
  });
  console.log(Object.entries(tally).map(([outcome, n]) => `${n} ${outcome}`).join(", "));
}

/** Marks the projects a Linux player can install. `false` stays until it is taken away by hand. */
async function linux(only) {
  const catalog = load();
  const items = chosen(catalog.items, only);
  const probes = await each(items, (item) => probe(item.repo, "linux"));
  let changed = 0;
  probes.forEach((found, i) => {
    const item = items[i];
    const there = found.outcome === "ok";
    if (found.outcome === "unknown") console.log(`?  ${item.id}  ${found.error}`);
    else if (there && item.linux === false) console.log(`=  ${item.id}  set aside, though ${found.tag} has ${found.file.name}`);
    else if (there !== Boolean(item.linux)) {
      item.linux = there;
      changed++;
      console.log(there ? `+  ${item.id}  ${found.tag}  ${found.file.name}` : `-  ${item.id}  ${found.outcome}`);
    }
  });
  console.log(`${changed} to change, ${catalog.items.filter((i) => i.linux).length} projects for Linux out of ${catalog.items.length}`);
  if (changed > 0 && write) save(catalog);
}

async function readList(source) {
  const raw = /^https:/.test(source) ? await (await fetch(source)).text() : fs.readFileSync(source, "utf8");
  const parsed = JSON.parse(raw);
  return Array.isArray(parsed) ? parsed : Object.values(parsed).find(Array.isArray);
}

async function fromList(source) {
  const listed = await readList(source);
  const downloads = downloadsIn(listed);
  const catalog = load();
  const [only, skip] = [ids("--only"), ids("--skip")];
  const fresh = listed.filter(
    (p) =>
      platformOf(p) &&
      p.repo &&
      p.game &&
      /^[A-Za-z0-9_-]{1,64}$/.test(p.id) &&
      (p.systems ?? ["windows"]).includes("windows") &&
      (only.length === 0 || only.includes(p.id)) &&
      !skip.includes(p.id) &&
      !catalog.items.some((i) => i.id.toLowerCase() === p.id.toLowerCase() || sameRepo(i.repo, p.repo))
  );
  const probes = await each(fresh, (p) => probe(p.repo));
  let added = 0;
  for (const [project, found] of fresh.map((p, i) => [p, probes[i]])) {
    if (found.outcome !== "ok") {
      console.log(`-  ${project.id}  ${project.game}: ${found.outcome} ${found.error ?? ""}`);
      continue;
    }
    const { tags, tags_en, n64_ids, ...entry } = entryFor(project, catalog.items);
    const cover = await coverFor(entry.name, entry.platform, catalog.items);
    const forLinux = (await probe(project.repo, "linux")).outcome === "ok";
    const complete = { ...entry, ...(cover ? { cover_url: cover } : {}), tags, tags_en, ...(n64_ids ? { n64_ids } : {}), ...(forLinux ? { linux: true } : {}) };
    place(complete, catalog.items, downloads);
    added++;
    const known = [project.downloads && `${project.downloads} downloads`, project.first && `first seen ${project.first}`, !cover && "no cover found"];
    console.log(`+  ${entry.id}  ${entry.name} (${entry.platform}), ${entry.project_name} ${found.tag}`);
    console.log(`     ${[entry.website, ...known].filter(Boolean).join(", ")}`);
  }
  console.log(`${added} to add out of ${fresh.length} not in the catalog yet (${catalog.items.length - added} there)`);
  if (added > 0 && write) save(catalog);
}

async function order(source) {
  const catalog = load();
  const downloads = downloadsIn(await readList(source));
  const before = catalog.items;
  catalog.items = ordered(before, downloads);
  for (const first of catalog.items.filter((i) => versionsOf(i, catalog.items)[0] === i)) {
    const was = versionsOf(first, before)[0];
    if (was !== first) console.log(`   ${first.name} (${first.platform}): ${first.project_name} before ${was.project_name}`);
  }
  console.log(`${before.filter(downloads).length} projects in order, ${before.filter((i) => !downloads(i)).length} unknown to this list left where they are`);
  if (write) save(catalog);
}

/** One version of a game at most is put forward, instead of the one Mango would choose by itself. */
function recommend(id) {
  const catalog = load();
  const item = catalog.items.find((i) => i.id === id);
  const versions = item ? versionsOf(item, catalog.items) : [];
  if (versions.length < 2) {
    console.log(item ? `${item.project_name} is the only version of ${item.name}` : `not listed  ${id}`);
    return;
  }
  const picked = rest.includes("--off") ? null : item;
  for (const version of versions) {
    delete version.recommended;
    if (version === picked) version.recommended = true;
  }
  console.log(`${item.name} (${item.platform}): ${picked ? picked.project_name : "Mango's own choice"}, among ${versions.map((v) => v.project_name).join(", ")}`);
  if (write) save(catalog);
}

/** The two-letter cartridge ID in a ROM's header, whatever its byte order. */
function cartridge(file) {
  const head = Buffer.alloc(0x40);
  const fd = fs.openSync(file, "r");
  fs.readSync(fd, head, 0, head.length, 0);
  fs.closeSync(fd);
  const magic = head.readUInt32BE(0);
  if (magic === 0x37804012) head.swap16();
  else if (magic === 0x40123780) head.swap32();
  else if (magic !== 0x80371240) return null;
  const id = head.toString("latin1", 0x3c, 0x3e);
  return /^[A-Z0-9]{2}$/.test(id) ? id : null;
}

function codes(folder) {
  const found = new Map();
  for (const file of fs.readdirSync(folder).filter((f) => /\.(z64|n64|v64)$/i.test(f))) {
    // "Legend of Zelda, The - Majora's Mask (Europe).n64" is "The Legend of Zelda: Majora's Mask"
    const title = file.replace(/\.\w+$/, "").replace(/\s*[([][^)\]]*[)\]]/g, "").replace(/^(.*?), (The|A|An)\b/i, "$2 $1");
    const id = cartridge(path.join(folder, file));
    if (id) found.set(normalized(title), (found.get(normalized(title)) ?? new Set()).add(id));
  }
  const catalog = load();
  let added = 0;
  for (const item of catalog.items.filter((i) => i.platform === "N64" && !i.n64_ids)) {
    const read = found.get(normalized(item.name));
    if (!read) continue;
    item.n64_ids = [...read];
    added++;
    console.log(`+  ${item.id}  ${item.name}: ${item.n64_ids.join(", ")}`);
  }
  const without = catalog.items.filter((i) => i.platform === "N64" && !i.n64_ids).length;
  console.log(`${added} to complete, ${without} N64 projects still without an ID (${found.size} titles read)`);
  if (added > 0 && write) save(catalog);
}

/** The box names libretro has for the consoles Mango emulates, which it matches with the player's ROMs. */
async function boxes() {
  const lists = [
    ["n64-boxes.txt", [["N64", "Nintendo_-_Nintendo_64"], ["64DD", "Nintendo_-_Nintendo_64DD"]]],
    ["snes-boxes.txt", [["SNES", "Nintendo_-_Super_Nintendo_Entertainment_System"]]],
  ];
  for (const [name, collections] of lists) await boxList(new URL(`../src-tauri/src/artwork/${name}`, import.meta.url), collections);
}

async function boxList(file, collections) {
  const lines = [];
  for (const [kind, repo] of collections) {
    const answer = await fetch(`https://api.github.com/repos/libretro-thumbnails/${repo}/git/trees/master?recursive=1`);
    if (!answer.ok) throw new Error(`${repo}: ${answer.status} ${answer.statusText}`);
    const tree = await answer.json();
    if (tree.truncated) throw new Error(`${repo}: the list was cut short`);
    const names = tree.tree
      .map((entry) => /^Named_Boxarts\/(.+)\.png$/.exec(entry.path)?.[1])
      .filter(Boolean)
      .sort();
    console.log(`${kind}: ${names.length} boxes`);
    lines.push(...names.map((name) => `${kind}\t${name}`));
  }
  const before = fs.existsSync(file) ? fs.readFileSync(file, "utf8").split("\n").filter(Boolean) : [];
  const added = lines.filter((l) => !before.includes(l)).length;
  const gone = before.filter((l) => !lines.includes(l)).length;
  console.log(`${added} new, ${gone} gone`);
  if (write && (added || gone)) fs.writeFileSync(file, lines.join("\n") + "\n");
}

if (command === "check") await check(args);
else if (command === "new" && args[0]) await fromList(args[0]);
else if (command === "order" && args[0]) await order(args[0]);
else if (command === "recommend" && args[0]) recommend(args[0]);
else if (command === "linux") await linux(args);
else if (command === "codes" && args[0]) codes(args[0]);
else if (command === "boxes") await boxes();
else {
  // The comment at the top of this file, whatever its line endings
  console.log(fs.readFileSync(new URL(import.meta.url), "utf8").split(/\r?\n\r?\n/)[0].replace(/^\/\/ ?/gm, ""));
  process.exitCode = 1;
}
