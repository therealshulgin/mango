import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { CatalogView } from "../src/components/CatalogView";
import { PLATFORMS, type PlatformFilterValue } from "../src/lib/platforms";
import type { CatalogItem } from "../src/types/mango";
import { cleanup, render, rerender } from "./support/render";

const project = (i: number, name: string, platform = "N64"): CatalogItem => ({
  id: `project-${i}`,
  name,
  project_name: `Project ${i}`,
  platform,
  description: "",
  repo: `owner/game-${i}`,
  adapter: "recomp_manifest",
  default_folder_name: `Game ${i}`,
  accent_color: "#FF6B4A",
  tags: [],
});

const nothing = () => {};

const catalog = (items: CatalogItem[], search = "", platformFilter: PlatformFilterValue = "all") =>
  React.createElement(CatalogView, {
    lang: "fr",
    catalog: items,
    catalogMeta: { items, source: "builtin", updated_at: "2026-12-19T20:35:40Z" },
    catalogStatus: {},
    platformFilter,
    onPlatformFilterChange: nothing,
    platforms: PLATFORMS,
    refreshingCatalog: false,
    library: [],
    search,
    defaultInstallDir: "C:\\Games",
    installingId: null,
    onInstall: nothing,
    onOpenGame: nothing,
    onChangeDefaultInstallDir: nothing,
    onRefreshCatalog: nothing,
    onToast: nothing,
  });

const tiles = () => [...document.querySelectorAll("[data-nav-tile]")];

describe("catalog", () => {
  after(cleanup);

  it("has every project of a long list on the page, by console or all together", async () => {
    // CAT-01: past its first rows, the catalog of a console was an empty page
    const items = [
      ...Array.from({ length: 157 }, (_, i) => project(i, `Racing Game ${i}`)),
      ...Array.from({ length: 105 }, (_, i) => project(200 + i, `Party Game ${i}`, "Switch")),
    ];
    await render(catalog(items));
    assert.equal(tiles().length, 262);
    await rerender(catalog(items.slice(0, 157), "", "N64"));
    assert.equal(tiles().length, 157);
  });

  it("finds a title whatever its accents and case, typed or written", async () => {
    // CAT-09
    const items = [project(1, "Pokémon Pokopia"), project(2, "Pokémon Snap"), project(3, "Ōdō Keishō"), project(4, "F-Zero X")];
    await render(catalog(items, "pokemon"));
    assert.equal(tiles().length, 2);
    await rerender(catalog(items, "POKÉMON snap"));
    assert.equal(tiles().length, 1);
    await rerender(catalog(items, "odo"));
    assert.equal(tiles().length, 1);
  });

  it("shows what a search leaves from its beginning", async () => {
    const items = Array.from({ length: 80 }, (_, i) => project(i, `Game ${i}`));
    await render(catalog(items));
    const page = document.querySelector("[data-nav-grid]") as HTMLElement;
    page.scrollTop = 9000;
    await rerender(catalog(items, "game 7"));
    assert.equal(page.scrollTop, 0);
  });
});
