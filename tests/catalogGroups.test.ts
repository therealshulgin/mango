import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { gameKey, groupCatalog, normalizedTitle, recompOf } from "../src/lib/catalogGroups";
import type { CatalogItem, GameEntry } from "../src/types/mango";

function item(overrides: Partial<CatalogItem>): CatalogItem {
  return {
    id: "id",
    name: "Ocarina of Time",
    project_name: "Project",
    platform: "N64",
    description: "",
    repo: "owner/repo",
    adapter: "recomp_manifest",
    default_folder_name: "Ocarina",
    accent_color: "#FF6B4A",
    tags: [],
    ...overrides,
  };
}

describe("catalog grouping and recomp matching", () => {
  it("normalizes accents, strips parenthetical project names, and preserves CJK scripts", () => {
    assert.equal(normalizedTitle("Pokémon Écarlate (Recomp)"), "pokemonecarlate");
    assert.notEqual(normalizedTitle("スーパーマリオ64"), normalizedTitle("マリオカート64"));
    assert.equal(
      gameKey({ platform: "Switch 2", name: "Ocarina of Time (HeyListen)" }),
      gameKey({ platform: "Switch 2", name: "Ocarina of Time" })
    );
  });

  it("ranks available and recommended projects ahead of unavailable ones", () => {
    const a = item({ id: "dead", repo: "a/dead", recommended: true });
    const b = item({ id: "live-rec", repo: "b/live", recommended: true });
    const c = item({ id: "live-plain", repo: "c/plain", recommended: false });
    const groups = groupCatalog([a, c, b], {
      dead: { state: "not_found", prerelease: false, checked_at: "2026-12-01T00:00:00Z" },
      "live-rec": { state: "ok", prerelease: false, checked_at: "2026-12-01T00:00:00Z" },
      "live-plain": { state: "ok", prerelease: false, checked_at: "2026-12-01T00:00:00Z" },
    });
    assert.equal(groups.length, 1);
    assert.deepEqual(
      groups[0].items.map((x) => x.id),
      ["live-rec", "live-plain", "dead"]
    );
  });

  it("matches emulated N64 and GameCube games to their catalog recomp", () => {
    const catalog = [
      item({ id: "sm64", name: "Super Mario 64", platform: "N64", n64_ids: ["SM"] }),
      item({
        id: "tp-gc",
        name: "Twilight Princess",
        platform: "GameCube",
        disc: { ids: ["GZ2E01@USA", "GZ2P01@EUR"], name: "Twilight Princess" },
      }),
    ];
    const emulatedN64 = {
      platform: "N64",
      adapter: "emulated",
      name: "Super Mario 64",
      rom: { path: "/sm64.z64", game_code: "NSME" },
    } as GameEntry;
    const emulatedGc = {
      platform: "GameCube",
      adapter: "emulated",
      name: "Twilight Princess",
      rom: { path: "/tp.rvz", game_code: "GZ2P01" },
    } as GameEntry;

    assert.equal(recompOf(emulatedN64, catalog)?.id, "sm64");
    assert.equal(recompOf(emulatedGc, catalog)?.id, "tp-gc");
  });
});
