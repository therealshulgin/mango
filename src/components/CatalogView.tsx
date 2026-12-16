import React, { useMemo, useRef } from "react";
import { CloudOff, FolderCog, RefreshCw } from "lucide-react";
import { useVirtualGrid } from "../hooks/useVirtualGrid";
import { api, isWebUrl } from "../lib/api";
import { formatBackendError, localizeCatalogItem, t, type Lang } from "../lib/i18n";
import { CatalogTile, formatReleaseDate, isUnavailable } from "./CatalogTile";
import { ConsoleMark, ExperimentalPill } from "./ConsoleMark";
import { groupCatalog, installedGame } from "../lib/catalogGroups";
import { PlatformFilter } from "./PlatformFilter";
import {
  PLATFORMS,
  PLATFORM_TITLES,
  countByPlatform,
  type Platform,
  type PlatformFilterValue,
} from "../lib/platforms";
import type {
  CatalogItem,
  CatalogItemStatus,
  CatalogResponse,
  GameEntry,
} from "../types/mango";

interface CatalogViewProps {
  lang: Lang;
  catalog: CatalogItem[];
  catalogMeta: CatalogResponse | null;
  /** Online availability per catalog item id (missing = not checked yet). */
  catalogStatus: Record<string, CatalogItemStatus>;
  platformFilter: PlatformFilterValue;
  onPlatformFilterChange: (value: PlatformFilterValue) => void;
  /** The consoles whose recomps the settings show. */
  platforms: readonly Platform[];
  refreshingCatalog: boolean;
  library: GameEntry[];
  search: string;
  defaultInstallDir: string;
  installingId: string | null;
  busy?: boolean;
  containerRef?: React.RefObject<HTMLDivElement | null>;
  onInstall: (item: CatalogItem, customDir?: string) => void;
  /** Opens the "choose a version" sheet of a game listed by several projects. */
  onOpenGame: (gameKey: string) => void;
  onChangeDefaultInstallDir: () => void;
  onRefreshCatalog: () => void;
  onToast: (msg: string) => void;
}

interface CatalogGridProps {
  items: CatalogItem[];
  catalogStatus: Record<string, CatalogItemStatus>;
  installedRepos: Set<string>;
  installingId: string | null;
  opBlocked: boolean;
  lang: Lang;
  scrollRef: React.RefObject<HTMLDivElement | null>;
  onPrimaryInstall: (item: CatalogItem) => void;
  onInstall: (item: CatalogItem, customDir?: string) => void;
  onOpenGame: (gameKey: string) => void;
  onOpenWebsite: (url: string) => void;
}

const CatalogGrid: React.FC<CatalogGridProps> = ({
  items,
  catalogStatus,
  installedRepos,
  installingId,
  opBlocked,
  lang,
  scrollRef,
  onPrimaryInstall,
  onInstall,
  onOpenGame,
  onOpenWebsite,
}) => {
  const wrapperRef = useRef<HTMLDivElement | null>(null);
  const gridRef = useRef<HTMLDivElement | null>(null);
  const groups = useMemo(() => groupCatalog(items, catalogStatus), [items, catalogStatus]);

  const virtual = useVirtualGrid({
    scrollRef,
    gridRef,
    wrapperRef,
    itemCount: groups.length,
    estimatedRowHeight: 295,
    threshold: 60,
    overscanRows: 2,
  });

  const visible = virtual.virtualized
    ? groups.slice(virtual.startIndex, virtual.endIndex)
    : groups;

  return (
    <div ref={wrapperRef}>
      {virtual.topSpacerPx > 0 && (
        <div style={{ height: virtual.topSpacerPx }} aria-hidden="true" />
      )}
      <div
        ref={gridRef}
        data-virtualized={virtual.virtualized ? "true" : undefined}
        className="grid gap-x-4 gap-y-6"
        style={{ gridTemplateColumns: "repeat(auto-fill, minmax(176px, 1fr))" }}
      >
        {visible.map((group) => {
          const item = group.items[0];
          if (group.items.length === 1) {
            const isInstalled = installedRepos.has(item.repo.toLowerCase());
            return (
              <CatalogTile
                key={group.key}
                navKey={group.key}
                lang={lang}
                item={item}
                status={catalogStatus[item.id]}
                installed={isInstalled}
                installing={installingId === item.id}
                blocked={opBlocked}
                onInstall={() => onPrimaryInstall(item)}
                onInstallElsewhere={async () => {
                  const dir = await api.pickFolder(
                    t(lang, "cat.pickFolderFor", { name: item.name })
                  );
                  if (dir) onInstall(item, dir);
                }}
                onOpenWebsite={() => item.website && onOpenWebsite(item.website)}
              />
            );
          }
          const installedItems = group.items.filter((i) =>
            installedRepos.has(i.repo.toLowerCase())
          );
          return (
            <CatalogTile
              key={group.key}
              navKey={group.key}
              lang={lang}
              item={{
                ...item,
                name: group.name,
                cover_url: item.cover_url ?? group.items.find((i) => i.cover_url)?.cover_url,
              }}
              status={catalogStatus[item.id]}
              installed={installedItems.length > 0}
              installing={group.items.some((i) => i.id === installingId)}
              blocked={opBlocked}
              onInstall={() => onOpenGame(group.key)}
              onInstallElsewhere={() => onOpenGame(group.key)}
              onOpenWebsite={() => onOpenGame(group.key)}
              variants={{
                count: group.items.length,
                installedLabel:
                  installedItems.length > 1
                    ? t(lang, "cat.installedSeveral", { count: installedItems.length })
                    : installedItems.length === 1
                      ? t(lang, "cat.installedProject", { name: installedItems[0].project_name })
                      : undefined,
                onChoose: () => onOpenGame(group.key),
              }}
            />
          );
        })}
      </div>
      {virtual.bottomSpacerPx > 0 && (
        <div style={{ height: virtual.bottomSpacerPx }} aria-hidden="true" />
      )}
    </div>
  );
};

export const CatalogView: React.FC<CatalogViewProps> = ({
  lang,
  catalog,
  catalogMeta,
  catalogStatus,
  platformFilter,
  onPlatformFilterChange,
  platforms,
  refreshingCatalog,
  library,
  search,
  defaultInstallDir,
  installingId,
  busy = false,
  containerRef,
  onInstall,
  onOpenGame,
  onChangeDefaultInstallDir,
  onRefreshCatalog,
  onToast,
}) => {
  const opBlocked = Boolean(installingId) || busy;
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const setScrollContainer = (el: HTMLDivElement | null) => {
    scrollRef.current = el;
    if (containerRef) {
      containerRef.current = el;
    }
  };

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    const matches = catalog.filter((item) => {
      if (platformFilter !== "all" && item.platform !== platformFilter) {
        return false;
      }
      if (!q) return true;
      const loc = localizeCatalogItem(lang, item);
      return (
        item.name.toLowerCase().includes(q) ||
        item.project_name.toLowerCase().includes(q) ||
        loc.description.toLowerCase().includes(q) ||
        loc.tags.some((tg) => tg.toLowerCase().includes(q))
      );
    });
    // Projects that can no longer be installed go last (stable sort keeps the rest in order)
    return matches.sort(
      (a, b) =>
        Number(isUnavailable(catalogStatus[a.id])) -
        Number(isUnavailable(catalogStatus[b.id]))
    );
  }, [catalog, catalogStatus, platformFilter, search, lang]);

  const installedRepos = useMemo(
    () =>
      new Set(
        library
          .filter((g) => !g.hidden)
          .map((g) => g.repo?.toLowerCase())
          .filter((r): r is string => Boolean(r))
      ),
    [library]
  );

  const platformCounts = useMemo(() => countByPlatform(catalog), [catalog]);

  // When the list last changed, and why it could not be read again if so
  const listDate = catalogMeta?.updated_at
    ? formatReleaseDate(catalogMeta.updated_at, lang)
    : null;
  const notRefreshed = catalogMeta?.warning
    ? formatBackendError(lang, catalogMeta.warning)
    : null;

  const handlePrimaryInstall = async (item: CatalogItem) => {
    const installed = installedGame(library, item);
    if (installed) {
      onInstall(item, installed.install_dir);
      return;
    }
    if (!defaultInstallDir.trim()) {
      const dir = await api.pickFolder(
        t(lang, "cat.pickFolderFor", { name: item.name })
      );
      if (dir) onInstall(item, dir);
      return;
    }
    onInstall(item);
  };

  const handleOpenWebsite = (url: string) => {
    if (!isWebUrl(url)) {
      onToast(t(lang, "cat.invalidUrl"));
      return;
    }
    api.openExternalUrl(url).catch((e) => onToast(formatBackendError(lang, e)));
  };

  // One tile per game: a game offered by several projects opens a sheet to pick one
  const renderGrid = (items: CatalogItem[]) => (
    <CatalogGrid
      items={items}
      catalogStatus={catalogStatus}
      installedRepos={installedRepos}
      installingId={installingId}
      opBlocked={opBlocked}
      lang={lang}
      scrollRef={scrollRef}
      onPrimaryInstall={handlePrimaryInstall}
      onInstall={onInstall}
      onOpenGame={onOpenGame}
      onOpenWebsite={handleOpenWebsite}
    />
  );

  return (
    <div
      ref={setScrollContainer}
      data-nav-grid=""
      className="flex-1 overflow-y-auto mango-scroll px-8 py-6 space-y-5 relative z-10"
    >
      {/* Header strip, default install dir picker and console filter */}
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="text-2xl font-extrabold tracking-tight">
              {t(lang, "cat.title")}
            </h1>
            {listDate && (
              <span
                title={notRefreshed ?? undefined}
                className="px-2.5 py-0.5 rounded-full text-[11px] font-semibold flex items-center gap-1.5"
                style={{
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-subtle)",
                  color: notRefreshed ? "var(--warning)" : "var(--text-secondary)",
                }}
              >
                {notRefreshed && <CloudOff className="w-3 h-3" />}
                {t(lang, notRefreshed ? "cat.notRefreshed" : "cat.updatedOn", {
                  date: listDate,
                })}
              </span>
            )}

            <button
              onClick={onRefreshCatalog}
              disabled={refreshingCatalog}
              title={t(lang, "cat.refreshCatalog")}
              className="p-1.5 rounded-full cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${refreshingCatalog ? "animate-spin" : ""}`}
              />
            </button>
          </div>
          <p className="text-sm mt-0.5" style={{ color: "var(--text-secondary)" }}>
            {t(lang, "cat.subtitle")}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-3">
          <button
            onClick={onChangeDefaultInstallDir}
            className="px-3.5 py-2 rounded-2xl text-xs font-semibold flex items-center gap-2 cursor-pointer hover:brightness-110 transition-all max-w-[320px]"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
            }}
            title={t(lang, "cat.changeDefaultDir")}
          >
            <FolderCog className="w-4 h-4 text-[var(--accent-text)] shrink-0" />
            <span className="truncate font-mono">
              {defaultInstallDir.trim() || t(lang, "cat.noDefaultDir")}
            </span>
          </button>

          {platforms.length > 1 && (
            <PlatformFilter
              lang={lang}
              value={platformFilter}
              onChange={onPlatformFilterChange}
              platforms={platforms}
              counts={platformCounts}
            />
          )}
        </div>
      </div>

      {/* Catalog Grid */}
      {filtered.length === 0 ? (
        <div
          className="rounded-3xl p-8 text-center text-sm font-semibold"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-muted)",
          }}
        >
          {t(lang, "cat.empty")}
        </div>
      ) : platformFilter === "all" && !search.trim() ? (
        // Everything: one titled part per console, newest first
        <div className="space-y-10 pb-8">
          {platforms.map((pf) => {
            const items = filtered.filter((item) => item.platform === pf);
            if (items.length === 0) return null;
            return (
              <section key={pf} className="space-y-4">
                <div className="flex items-center gap-2.5">
                  <ConsoleMark platform={pf} />
                  <h2 className="text-lg font-extrabold tracking-tight">
                    {PLATFORM_TITLES[pf]}
                  </h2>
                  <ExperimentalPill lang={lang} platform={pf} />
                  <button
                    type="button"
                    // The same filter as in the header: one stop less for the controller
                    data-nav-skip=""
                    onClick={() => onPlatformFilterChange(pf)}
                    title={PLATFORM_TITLES[pf]}
                    className="px-2 py-0.5 rounded-full text-[11px] font-bold tabular-nums cursor-pointer hover:brightness-110"
                    style={{
                      background: "var(--bg-surface)",
                      border: "1px solid var(--border-subtle)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    {items.length}
                  </button>
                </div>
                {renderGrid(items)}
              </section>
            );
          })}
          {/* A remote catalog may list a console Mango does not know yet */}
          {filtered.some((item) => !(PLATFORMS as readonly string[]).includes(item.platform)) && (
            <section className="space-y-4">
              <h2 className="text-lg font-extrabold tracking-tight">
                {t(lang, "cat.otherPlatforms")}
              </h2>
              {renderGrid(
                filtered.filter(
                  (item) => !(PLATFORMS as readonly string[]).includes(item.platform)
                )
              )}
            </section>
          )}
        </div>
      ) : (
        renderGrid(filtered)
      )}
    </div>
  );
};
