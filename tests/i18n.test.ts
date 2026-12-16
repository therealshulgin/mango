import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { en } from "../src/lib/i18n/en";
import { fr } from "../src/lib/i18n/fr";
import {
  CODED_ERRORS,
  formatBackendError,
  resolveLang,
  t,
  tCount,
  type TranslationKey,
} from "../src/lib/i18n";

function placeholders(text: string): string[] {
  return [...new Set(text.match(/\{[a-zA-Z0-9_]+\}/g) ?? [])].sort();
}

describe("i18n dictionaries", () => {
  it("keeps exact key parity between French and English", () => {
    const frKeys = Object.keys(fr).sort();
    const enKeys = Object.keys(en).sort();
    const missingInEn = frKeys.filter((k) => !(k in en));
    const missingInFr = enKeys.filter((k) => !(k in fr));
    assert.deepEqual(missingInEn, [], `Missing keys in en.ts: ${missingInEn.join(", ")}`);
    assert.deepEqual(missingInFr, [], `Missing keys in fr.ts: ${missingInFr.join(", ")}`);
    assert.ok(frKeys.length > 400, `Expected 400+ i18n keys, got ${frKeys.length}`);
  });

  it("keeps non-empty strings and matching {param} placeholders in both languages", () => {
    for (const key of Object.keys(fr) as TranslationKey[]) {
      const frVal = fr[key];
      const enVal = en[key];
      assert.ok(frVal.trim().length > 0, `Empty fr value for ${key}`);
      assert.ok(enVal.trim().length > 0, `Empty en value for ${key}`);
      assert.deepEqual(
        placeholders(enVal),
        placeholders(frVal),
        `Placeholder mismatch for ${key}: fr=${frVal} | en=${enVal}`
      );
    }
  });

  it("maps every CODED_ERRORS entry to the exact {placeholders} of fr and en", () => {
    for (const [code, [tKey, ...params]] of Object.entries(CODED_ERRORS)) {
      assert.ok(tKey in fr, `CODED_ERRORS[${code}] points to missing fr key ${tKey}`);
      assert.ok(tKey in en, `CODED_ERRORS[${code}] points to missing en key ${tKey}`);
      const expected = [...new Set(params.map((p) => `{${p}}`))].sort();
      assert.deepEqual(
        placeholders(fr[tKey]),
        expected,
        `CODED_ERRORS[${code}] (${tKey}) fr placeholder mismatch: expected ${expected.join(", ")} got ${placeholders(fr[tKey]).join(", ")}`
      );
      assert.deepEqual(
        placeholders(en[tKey]),
        expected,
        `CODED_ERRORS[${code}] (${tKey}) en placeholder mismatch: expected ${expected.join(", ")} got ${placeholders(en[tKey]).join(", ")}`
      );
    }
  });

  it("keeps strict release version parity across all manifests", () => {
    const repoRoot = path.resolve(process.cwd());
    const pkg = JSON.parse(fs.readFileSync(path.join(repoRoot, "package.json"), "utf8")) as {
      version: string;
    };
    const tauriConf = JSON.parse(
      fs.readFileSync(path.join(repoRoot, "src-tauri/tauri.conf.json"), "utf8")
    ) as { version: string };
    const tauriLinuxConf = JSON.parse(
      fs.readFileSync(path.join(repoRoot, "src-tauri/tauri.linux.conf.json"), "utf8")
    ) as Record<string, unknown>;
    const cargoToml = fs.readFileSync(path.join(repoRoot, "src-tauri/Cargo.toml"), "utf8");
    const cargoVersion = /^version\s*=\s*"([^"]+)"/m.exec(cargoToml)?.[1];

    assert.ok(pkg.version, "package.json version missing");
    assert.equal(tauriConf.version, pkg.version, "tauri.conf.json version must match package.json");
    assert.equal(cargoVersion, pkg.version, "Cargo.toml version must match package.json");
    assert.equal(
      "version" in tauriLinuxConf,
      false,
      "tauri.linux.conf.json must inherit version from tauri.conf.json"
    );
  });

  it("formats interpolation, pluralization, and backend error codes safely", () => {
    assert.equal(resolveLang("en-US"), "en");
    assert.equal(resolveLang("fr-FR"), "fr");
    assert.equal(resolveLang(undefined), "fr");

    // Literal `$$` in game names must not be expanded as a regex replacement pattern
    const rendered = t("en", "toast.removed", { name: "Super $$ Mario" });
    assert.ok(rendered.includes("Super $$ Mario"), rendered);

    // French treats 0 as singular while English treats 0 as plural
    assert.equal(tCount("fr", "setup.wii", 0), "0 jeu Wii");
    assert.equal(tCount("fr", "setup.wii", 2), "2 jeux Wii");
    assert.equal(tCount("en", "setup.wii", 0), "0 Wii games");
    assert.equal(tCount("en", "setup.wii", 1), "1 Wii game");

    const errMsg = formatBackendError("en", "GAME_NOT_FOUND");
    assert.ok(!errMsg.includes("GAME_NOT_FOUND"), errMsg);
  });
});
