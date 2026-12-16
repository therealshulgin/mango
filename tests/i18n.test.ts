import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { en } from "../src/lib/i18n/en";
import { fr } from "../src/lib/i18n/fr";
import { formatBackendError, resolveLang, t, tCount, type TranslationKey } from "../src/lib/i18n";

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
