import React, { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ClipboardCopy,
  Cloud,
  FolderCog,
  HardDrive,
  RefreshCw,
} from "lucide-react";
import { api, isWebUrl } from "../lib/api";
import { formatBackendError, localizeCatalogItem, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import { CatalogTile, isUnavailable } from "./CatalogTile";
import { groupCatalog } from "../lib/catalogGroups";
import { PlatformFilter } from "./PlatformFilter";
import {
  PLATFORMS,
  PLATFORM_TITLES,
  countByPlatform,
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
  catalogUrl: string;
  platformFilter: PlatformFilterValue;
  onPlatformFilterChange: (value: PlatformFilterValue) => void;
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
  onSaveCatalogUrl: (url: string) => void;
  onToast: (msg: string) => void;
}

export const CatalogView: React.FC<CatalogViewProps> = ({
  lang,
  catalog,
  catalogMeta,
  catalogStatus,
  catalogUrl,
  platformFilter,
  onPlatformFilterChange,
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
  onSaveCatalogUrl,
  onToast,
}) => {
  const [remotePanelOpen, setRemotePanelOpen] = useState(false);
  const [draftUrl, setDraftUrl] = useState(catalogUrl);
  const opBlocked = Boolean(installingId) || busy;

  useEffect(() => {
    setDraftUrl(catalogUrl);
  }, [catalogUrl]);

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
          .map((g) => g.repo?.toLowerCase())
          .filter((r): r is string => Boolean(r))
      ),
    [library]
  );

  const platformCounts = useMemo(() => countByPlatform(catalog), [catalog]);

  const sourceLabel =
    catalogMeta?.source === "remote"
      ? t(lang, "cat.sourceRemote")
      : catalogMeta?.source === "cache"
        ? t(lang, "cat.sourceCache")
        : t(lang, "cat.sourceBuiltin");

  const handleCopyTemplate = async () => {
    try {
      const json = await api.exportCatalogJson();
      await navigator.clipboard.writeText(json);
      sounds.confirm();
      onToast(t(lang, "cat.templateCopied"));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    }
  };

  const handlePrimaryInstall = async (
    item: CatalogItem,
    isInstalled: boolean
  ) => {
    if (isInstalled || !defaultInstallDir.trim()) {
      const dir = await api.pickFolder(
        t(lang, "cat.pickFolderFor", { name: item.name })
      );
      if (dir) onInstall(item, dir);
      return;
    }
    onInstall(item);
  };

  const handleOpenWebsite = (url: string) => {
    if (!isWebUrl(url, true)) {
      onToast(t(lang, "cat.invalidUrl"));
      return;
    }
    api.openExternalUrl(url).catch((e) => onToast(formatBackendError(lang, e)));
  };

  // One tile per game: a game offered by several projects opens a sheet to pick one
  const renderGrid = (items: CatalogItem[]) => (
    <div
      className="grid gap-x-4 gap-y-6"
      style={{ gridTemplateColumns: "repeat(auto-fill, minmax(176px, 1fr))" }}
    >
      {groupCatalog(items, catalogStatus).map((group) => {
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
              onInstall={() => handlePrimaryInstall(item, isInstalled)}
              onInstallElsewhere={async () => {
                const dir = await api.pickFolder(
                  t(lang, "cat.pickFolderFor", { name: item.name })
                );
                if (dir) onInstall(item, dir);
              }}
              onOpenWebsite={() => item.website && handleOpenWebsite(item.website)}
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
  );

  return (
    <div
      ref={containerRef}
      data-nav-grid=""
      className="flex-1 overflow-y-auto mango-scroll px-8 py-6 space-y-5 relative z-10"
    >
      {/* Header strip + default install dir picker + remote source */}
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="text-2xl font-extrabold tracking-tight">
              {t(lang, "cat.title")}
            </h1>
            <button
              onClick={() => {
                sounds.tick();
                setDraftUrl(catalogUrl);
                setRemotePanelOpen((v) => !v);
              }}
              className="px-2.5 py-0.5 rounded-full text-[11px] font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
              style={{
                background:
                  catalogMeta?.source === "remote"
                    ? "rgba(56, 189, 248, 0.16)"
                    : "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                color:
                  catalogMeta?.source === "remote"
                    ? "var(--info)"
                    : "var(--text-secondary)",
              }}
            >
              {catalogMeta?.source === "remote" ? (
                <Cloud className="w-3 h-3" />
              ) : (
                <HardDrive className="w-3 h-3" />
              )}
              <span>{sourceLabel}</span>
            </button>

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

          <PlatformFilter
            lang={lang}
            value={platformFilter}
            onChange={onPlatformFilterChange}
            counts={platformCounts}
          />
        </div>
      </div>

      {/* Collapsible Remote catalog.json configuration bar */}
      {remotePanelOpen && (
        <div
          className="rounded-3xl p-4 space-y-3 animate-fade-up"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-strong)",
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs font-bold flex items-center gap-2">
              <Cloud className="w-4 h-4 text-[var(--info)]" />
              <span>{t(lang, "cat.remoteConfig")}</span>
            </div>
            <button
              onClick={handleCopyTemplate}
              className="px-3 py-1 rounded-full text-[11px] font-semibold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <ClipboardCopy className="w-3 h-3" />
              <span>{t(lang, "cat.copyTemplate")}</span>
            </button>
          </div>

          <div className="flex flex-wrap gap-2">
            <input
              value={draftUrl}
              onChange={(e) => setDraftUrl(e.target.value)}
              placeholder={t(lang, "cat.remoteUrlPlaceholder")}
              className="flex-1 min-w-[260px] px-3.5 py-2 rounded-2xl text-xs font-mono outline-none"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-primary)",
              }}
            />
            <button
              onClick={() => {
                sounds.confirm();
                onSaveCatalogUrl(draftUrl.trim());
              }}
              className="px-4 py-2 rounded-2xl text-xs font-bold text-white cursor-pointer hover:brightness-110"
              style={{
                background:
                  "var(--accent-gradient)",
              }}
            >
              {t(lang, "cat.saveRemoteUrl")}
            </button>
          </div>

          {catalogMeta?.warning && (
            <div
              className="text-[11px] text-[var(--warning)] flex items-start gap-1.5 select-text"
              title={formatBackendError(lang, catalogMeta.warning)}
            >
              <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
              <span className="break-words">{formatBackendError(lang, catalogMeta.warning)}</span>
            </div>
          )}
        </div>
      )}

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
          {PLATFORMS.map((pf) => {
            const items = filtered.filter((item) => item.platform === pf);
            if (items.length === 0) return null;
            return (
              <section key={pf} className="space-y-4">
                <div className="flex items-center gap-2.5">
                  {pf === "N64" ? (
                    // The four colors of the Nintendo 64 logo
                    <span className="flex gap-0.5" aria-hidden="true">
                      {["#E4000F", "#00953A", "#0050B5", "#FFC20E"].map((c) => (
                        <span key={c} className="w-2 h-2 rounded-[3px]" style={{ background: c }} />
                      ))}
                    </span>
                  ) : (
                    <span
                      className="w-1.5 h-5 rounded-full"
                      style={{ background: "var(--accent-solid)" }}
                      aria-hidden="true"
                    />
                  )}
                  <h2 className="text-lg font-extrabold tracking-tight">
                    {PLATFORM_TITLES[pf]}
                  </h2>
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
