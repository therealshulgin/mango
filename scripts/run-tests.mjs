import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const outDir = path.join(root, ".test-dist");
const tscBin = path.join(root, "node_modules", "typescript", "bin", "tsc");

fs.rmSync(outDir, { recursive: true, force: true });

const build = spawnSync(process.execPath, [tscBin, "-p", "tsconfig.test.json"], {
  cwd: root,
  stdio: "inherit",
});
if (build.status !== 0) {
  process.exit(build.status ?? 1);
}

fs.writeFileSync(path.join(outDir, "package.json"), JSON.stringify({ type: "commonjs" }));

function collectTests(dir) {
  const results = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...collectTests(full));
    } else if (entry.name.endsWith(".test.js")) {
      results.push(full);
    }
  }
  return results.sort();
}

const testFiles = collectTests(path.join(outDir, "tests"));
if (testFiles.length === 0) {
  console.error("No compiled test files found in .test-dist/tests");
  process.exit(1);
}

const run = spawnSync(process.execPath, ["--test", ...testFiles], {
  cwd: root,
  stdio: "inherit",
});
process.exit(run.status ?? 1);
