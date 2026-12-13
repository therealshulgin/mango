// What a project publishes, and whether Mango can install it. Read on public web pages only: the
// GitHub API and its quota are left alone.
//
// The rules are the app's own, to change together:
// - which release: the latest stable one, else the newest with a build for the system (updater/pages.rs);
// - which file: `score_windows_asset` and `score_linux_asset` (updater/release.rs);
// - what it leaves to run: a manifest whose programs are there (scanner/manifest.rs), a program
//   (`find_fallback_exe` in updater/files.rs), or an exefs / romfs game (scanner/known.rs).

import zlib from "node:zlib";

const HEADERS = { "User-Agent": "mango-catalog" };

/** A page, asked again later when the site is busy: "too many requests" does not mean "no release". */
async function get(url, options = {}) {
  for (let wait = 5; ; wait *= 2) {
    const headers = { ...HEADERS, ...options.headers };
    const answer = await fetch(url, { ...options, headers, signal: AbortSignal.timeout(30_000) });
    if (answer.status !== 429 && answer.status < 500) return answer;
    if (wait > 80) throw new Error(`HTTP ${answer.status}`);
    const asked = Number(answer.headers.get("retry-after")) || 0;
    await new Promise((done) => setTimeout(done, Math.min(Math.max(wait, asked), 120) * 1000));
  }
}

function scoreForWindows(name) {
  const lc = name.toLowerCase();
  const isZip = lc.endsWith(".zip");
  if (!isZip && !lc.endsWith(".exe")) return null;
  if (["linux", "macos", "darwin", "appimage", "android"].some((os) => lc.includes(os))) return null;
  const tokens = lc.split(/[^a-z0-9]+/).filter(Boolean);
  const has = (...words) => tokens.some((t) => words.includes(t));
  if (has("src", "source", "sources", "symbols", "pdb", "dbgsym", "decky", "arm64", "aarch64")) return null;
  let score = isZip ? 100 : 40;
  if (lc.includes("win")) score += isZip ? 50 : 20;
  if (["x86_64", "x64", "amd64", "win64"].some((a) => lc.includes(a))) score += 25;
  if (isZip && has("setup")) score += 20;
  if (!isZip && (lc.includes("launcher") || has("setup"))) score += 30;
  if (has("update", "updater", "patch", "hotfix", "debug", "dbg")) score -= 60;
  if (["noavx", "no-avx", "no_avx", "non-avx"].some((m) => lc.includes(m)) || has("compat")) score -= 40;
  return score;
}

const isAppImage = (name) => /\.appimage$/i.test(name);

function scoreForLinux(name) {
  const lc = name.toLowerCase();
  const holds = (...words) => words.some((word) => lc.includes(word));
  const tokens = lc.split(/[^a-z0-9]+/).filter(Boolean);
  const has = (...words) => tokens.some((t) => words.includes(t));
  const deck = holds("steamdeck", "steam-deck", "steam_deck", "steamos");
  const archive = /\.(tar\.gz|tgz|tar\.xz|zip)$/.test(lc) && (deck || holds("linux", "appimage"));
  if (!isAppImage(lc) && !archive) return null;
  if (holds("windows", "win32", "win64", "macos", "darwin", "android", "flatpak")) return null;
  if (has("src", "source", "sources", "symbols", "dbgsym", "decky")) return null;
  const in64Bits = holds("x86_64", "x86-64", "x64", "amd64");
  if (has("i386", "i486", "i586", "i686", "ia32") || (has("x86") && !in64Bits)) return null;
  if (has("arm64", "aarch64", "armhf", "armv7", "armv7l", "arm")) return null;
  let score = isAppImage(lc) ? 150 : holds("appimage") ? 130 : 100;
  if (in64Bits) score += 25;
  if (deck) score -= 40;
  if (has("update", "updater", "patch", "hotfix", "debug", "dbg")) score -= 60;
  if (holds("noavx", "no-avx", "no_avx", "non-avx") || has("compat")) score -= 40;
  return score;
}

const SYSTEMS = {
  windows: { score: scoreForWindows, none: "no Windows build" },
  linux: { score: scoreForLinux, none: "no Linux build" },
};

/** The file Mango would download: the best score, then the biggest, or the plainest name of two AppImages. */
function pickFile(files, system) {
  const plainer = (a, b) => (isAppImage(a.name) && isAppImage(b.name) ? a.name.length - b.name.length : 0);
  return files
    .map((file) => ({ ...file, score: SYSTEMS[system].score(file.name) }))
    .filter((file) => file.score !== null)
    .sort((a, b) => b.score - a.score || plainer(a, b) || b.size - a.size)[0];
}

// ---- GitHub ----

const UNITS = { Bytes: 1, KB: 1024, MB: 1024 ** 2, GB: 1024 ** 3 };

/** `Game%20Setup.zip` is "Game Setup.zip"; a "%" that stands for itself stays. */
const plainName = (text) => {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
};

async function githubFiles(repo, tag) {
  const page = await get(`https://github.com/${repo}/releases/expanded_assets/${encodeURIComponent(tag)}`);
  if (!page.ok) return [];
  return (await page.text())
    .split("<li")
    .slice(1)
    .flatMap((row) => {
      const href = /href="([^"]*\/releases\/download\/[^"]+)"/.exec(row);
      if (!href) return [];
      const size = /(\d+(?:\.\d+)?) (Bytes|KB|MB|GB)/.exec(row);
      return [{
        name: plainName(href[1].split("/").pop()),
        size: size ? Number(size[1]) * UNITS[size[2]] : 0,
        url: `https://github.com${href[1]}`,
      }];
    });
}

async function githubRelease(repo, system) {
  const latest = await get(`https://github.com/${repo}/releases/latest`, { method: "HEAD", redirect: "manual" });
  if ([404, 451].includes(latest.status)) return { outcome: "gone" };
  const to = latest.headers.get("location") ?? "";
  const moved = /^https:\/\/github\.com\/([^/]+\/[^/]+)\/releases\/latest$/.exec(to);
  if (moved) return { ...(await githubRelease(moved[1], system)), moved: moved[1] };
  const stable = /\/releases\/tag\/([^?#]+)$/.exec(to);
  const tags = stable ? [decodeURIComponent(stable[1])] : [];
  if (stable) {
    const file = pickFile(await githubFiles(repo, tags[0]), system);
    if (file) return { tag: tags[0], file };
  }
  const feed = await get(`https://github.com/${repo}/releases.atom`);
  // An entry's own link, not one of its notes
  const listed = feed.ok ? [...(await feed.text()).matchAll(/<link [^>]*href="[^"]*\/releases\/tag\/([^"]+)"/g)] : [];
  tags.push(...listed.map((m) => plainName(m[1])).filter((tag) => !tags.includes(tag)));
  if (tags.length === 0) return { outcome: "no release" };
  for (const tag of tags.slice(0, 6)) {
    const file = pickFile(await githubFiles(repo, tag), system);
    if (file) return { tag, prerelease: true, file };
  }
  return { outcome: SYSTEMS[system].none };
}

// ---- Forgejo and Gitea (their API has no such quota) ----

async function forgejoRelease(repo, system) {
  const [host, owner, name] = repo.split("/");
  const answer = await get(`https://${host}/api/v1/repos/${owner}/${name}/releases?limit=30`);
  if (answer.status === 404) return { outcome: "gone" };
  if (!answer.ok) throw new Error(`HTTP ${answer.status}`);
  const releases = (await answer.json())
    .filter((r) => !r.draft)
    .sort((a, b) => a.prerelease - b.prerelease || String(b.published_at).localeCompare(a.published_at));
  if (releases.length === 0) return { outcome: "no release" };
  for (const release of releases) {
    const file = pickFile(
      (release.assets ?? []).map((a) => ({ name: a.name, size: a.size ?? 0, url: a.browser_download_url })),
      system
    );
    if (file) return { tag: release.tag_name, prerelease: release.prerelease, file };
  }
  return { outcome: SYSTEMS[system].none };
}

// ---- A remote zip: its list, read in its last bytes, and one file of it, never the whole ----

async function bytes(url, range) {
  const part = await get(url, { headers: { Range: `bytes=${range}` } });
  if (part.status !== 206) throw new Error(`range refused (HTTP ${part.status})`);
  const total = Number((part.headers.get("content-range") ?? "").split("/")[1]);
  return { data: Buffer.from(await part.arrayBuffer()), total };
}

async function listZip(url) {
  const { total } = await bytes(url, "0-0");
  const { data: tail } = await bytes(url, `${Math.max(0, total - 65_557)}-${total - 1}`);
  const end = tail.lastIndexOf(Buffer.from("PK\x05\x06", "latin1"));
  if (end < 0) throw new Error("not a zip");
  let [size, offset] = [tail.readUInt32LE(end + 12), tail.readUInt32LE(end + 16)];
  if (offset === 0xffffffff || size === 0xffffffff || tail.readUInt16LE(end + 10) === 0xffff) {
    const at = Number(tail.readBigUInt64LE(end - 12));
    const { data } = await bytes(url, `${at}-${at + 55}`);
    [size, offset] = [Number(data.readBigUInt64LE(40)), Number(data.readBigUInt64LE(48))];
  }
  const { data: directory } = await bytes(url, `${offset}-${offset + size - 1}`);
  const entries = [];
  for (let at = 0; at + 46 <= directory.length && directory.readUInt32LE(at) === 0x02014b50; ) {
    const [name, extra, comment] = [28, 30, 32].map((field) => directory.readUInt16LE(at + field));
    entries.push({
      name: directory.toString("utf8", at + 46, at + 46 + name).replaceAll("\\", "/"),
      deflated: directory.readUInt16LE(at + 10) === 8,
      size: directory.readUInt32LE(at + 20),
      offset: directory.readUInt32LE(at + 42),
    });
    at += 46 + name + extra + comment;
  }
  return entries;
}

async function readFromZip(url, entry) {
  const { data: head } = await bytes(url, `${entry.offset}-${entry.offset + 29}`);
  const start = entry.offset + 30 + head.readUInt16LE(26) + head.readUInt16LE(28);
  const { data } = await bytes(url, `${start}-${start + entry.size - 1}`);
  return (entry.deflated ? zlib.inflateRawSync(data) : data).toString("utf8");
}

const HELPERS = /^(unins|vc_?redist|dxsetup|createdump|crashpad|crash_handler|unitycrashhandler|python|ffmpeg)/i;

/** The manifest starts a program that is there, or that another one, there too, will build. */
function manifestRuns(manifest, files) {
  const there = new Set(files.map((f) => f.toLowerCase()));
  const inArchive = (p) =>
    there.has(p.replace(/^\{install\}[/\\]|^\.[/\\]/, "").replaceAll("\\", "/").toLowerCase());
  const windows = (step) =>
    [manifest[step]?.program].flat().filter((p) => typeof p === "string" && /\.(exe|bat|cmd)$/i.test(p));
  const starts = windows("start");
  return starts.some(inArchive) || (starts.length > 0 && windows("prepare").some(inArchive));
}

async function leavesSomethingToRun(url) {
  const entries = await listZip(url);
  // Everything in one folder: Mango takes it out of it
  const tops = new Set(entries.map((e) => e.name.split("/")[0]));
  const inside = tops.size === 1 && entries.some((e) => e.name.includes("/")) ? `${[...tops][0]}/` : "";
  const files = entries.map((e) => e.name.slice(inside.length)).filter((f) => f && !f.endsWith("/"));
  const manifest = entries.find((e) => e.name.toLowerCase() === `${inside}recomplauncher.json`.toLowerCase());
  if (manifest) {
    const text = (await readFromZip(url, manifest)).replace(/^\uFEFF/, "");
    if (manifestRuns(JSON.parse(text), files)) return true;
  }
  return files.some((f) => /^(exefs|romfs)\//i.test(f) || (/^[^/]+\.exe$/i.test(f) && !HELPERS.test(f)));
}

/** A Linux zip holds one AppImage or one tarball, or the game with its program at the root. */
async function leavesALinuxProgram(url) {
  const files = (await listZip(url)).map((e) => e.name).filter((name) => !name.endsWith("/"));
  const tops = new Set(files.map((f) => f.split("/")[0]));
  const root = files.map((f) => (tops.size === 1 ? f.slice(f.indexOf("/") + 1) : f)).filter((f) => !f.includes("/"));
  return root.some((f) => /\.(appimage|tar\.gz|tgz|tar\.xz|sh|x86_64)$/i.test(f) || !f.includes("."));
}

/**
 * `outcome` is "ok", "gone", "no release", "no Windows build" or "no Linux build", "nothing to run",
 * or "unknown" with its `error` when the project could not be looked at.
 */
export async function probe(repo, system = "windows") {
  try {
    const path = repo.replace(/^forgejo:/, "");
    const found = await (path.split("/").length === 3 ? forgejoRelease : githubRelease)(path, system);
    if (found.outcome) return found;
    const { name, url } = found.file;
    // A tarball is only listed once downloaded whole: it is taken at its word
    const runs = !/\.zip$/i.test(name) || (await (system === "linux" ? leavesALinuxProgram : leavesSomethingToRun)(url));
    return { ...found, outcome: runs ? "ok" : "nothing to run" };
  } catch (e) {
    return { outcome: "unknown", error: e.message };
  }
}
