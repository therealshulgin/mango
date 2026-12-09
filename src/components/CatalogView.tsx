import React, { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ClipboardCopy,
  Cloud,
  Download,
  ExternalLink,
  FolderCog,
  HardDrive,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { api, isWebUrl } from "../lib/api";
import { formatBackendError, localizeCatalogItem, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type {
  CatalogItem,
  CatalogItemStatus,
  CatalogResponse,
  GameEntry,
} from "../types/mango";

function isUnavailable(status?: CatalogItemStatus): boolean {
  return status?.state === "not_found" || status?.state === "no_release";
}

function formatReleaseDate(iso: string, lang: Lang): string | null {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  return d.toLocaleDateString(lang === "en" ? "en-GB" : "fr-FR", {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

interface CatalogViewProps {
  lang: Lang;
  catalog: CatalogItem[];
  catalogMeta: CatalogResponse | null;
  /** Online availability per catalog item id (missing = not checked yet). */
  catalogStatus: Record<string, CatalogItemStatus>;
  catalogUrl: string;
  refreshingCatalog: boolean;
  library: GameEntry[];
  search: string;
  defaultInstallDir: string;
  installingId: string | null;
  busy?: boolean;
  containerRef?: React.RefObject<HTMLDivElement | null>;
  onInstall: (item: CatalogItem, customDir?: string) => void;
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
  refreshingCatalog,
  library,
  search,
  defaultInstallDir,
  installingId,
  busy = false,
  containerRef,
  onInstall,
  onChangeDefaultInstallDir,
  onRefreshCatalog,
  onSaveCatalogUrl,
  onToast,
}) => {
  const [platformFilter, setPlatformFilter] = useState<
    "all" | "Switch 2" | "Switch"
  >("all");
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
      const loc = localizeCatalogItem(lang, item.id, item.description, item.tags);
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

  return (
    <div
      ref={containerRef}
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

          <div
            className="flex p-1 rounded-full gap-1"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            {(["all", "Switch 2", "Switch"] as const).map((pf) => (
              <button
                key={pf}
                onClick={() => {
                  sounds.tick();
                  setPlatformFilter(pf);
                }}
                className="px-3.5 py-1 rounded-full text-xs font-bold cursor-pointer transition-all"
                style={
                  platformFilter === pf
                    ? { background: "var(--accent-solid)", color: "#fff" }
                    : { color: "var(--text-secondary)" }
                }
              >
                {pf === "all" ? t(lang, "cat.all") : pf}
              </button>
            ))}
          </div>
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
              title={catalogMeta.warning}
            >
              <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
              <span className="break-words">{catalogMeta.warning}</span>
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
      ) : (
      <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4 pb-8">
        {filtered.map((item) => {
          const isInstalled = installedRepos.has(item.repo.toLowerCase());
          const isBusy = installingId === item.id;
          const loc = localizeCatalogItem(
            lang,
            item.id,
            item.description,
            item.tags
          );
          const status = catalogStatus[item.id];
          const unavailable = isUnavailable(status);
          const notFound = status?.state === "not_found";
          const unavailableReason = unavailable
            ? t(lang, notFound ? "cat.unavailableNotFound" : "cat.unavailableNoRelease")
            : undefined;
          const releaseDate = status?.published_at
            ? formatReleaseDate(status.published_at, lang)
            : null;
          return (
            <div
              key={item.id}
              className="rounded-3xl p-5 flex flex-col justify-between gap-4 transition-all hover:-translate-y-0.5"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                opacity: unavailable ? 0.6 : 1,
              }}
            >
              <div className="space-y-3">
                <div className="flex items-start justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span
                      className="w-3 h-3 rounded-full shrink-0"
                      style={{ background: item.accent_color }}
                    />
                    <span className="text-xs font-bold uppercase tracking-wider opacity-75">
                      {item.platform} · {item.project_name}
                    </span>
                  </div>
                  {unavailable ? (
                    <span
                      className="px-2.5 py-0.5 rounded-full text-[10px] font-bold flex items-center gap-1 shrink-0"
                      style={{
                        background: notFound
                          ? "rgba(248, 113, 113, 0.14)"
                          : "rgba(251, 191, 36, 0.14)",
                        color: notFound ? "var(--danger)" : "var(--warning)",
                      }}
                      title={unavailableReason}
                    >
                      <AlertTriangle className="w-3 h-3" />
                      {t(lang, notFound ? "cat.statusNotFound" : "cat.statusNoRelease")}
                    </span>
                  ) : (
                    isInstalled && (
                      <span className="px-2.5 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/15 text-[var(--success)] flex items-center gap-1">
                        <CheckCircle2 className="w-3 h-3" />
                        {t(lang, "cat.installed")}
                      </span>
                    )
                  )}
                </div>

                <div>
                  <h3 className="text-base font-extrabold leading-snug">
                    {item.name}
                  </h3>
                  <p
                    className="text-xs leading-relaxed mt-1.5"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {loc.description}
                  </p>
                  {unavailable ? (
                    <p
                      className="text-[11px] font-semibold leading-snug mt-1.5"
                      style={{ color: notFound ? "var(--danger)" : "var(--warning)" }}
                    >
                      {unavailableReason}
                    </p>
                  ) : (
                    status?.latest_tag && (
                      <p
                        className="text-[11px] font-semibold mt-1.5 flex flex-wrap items-center gap-1.5"
                        style={{ color: "var(--text-muted)" }}
                      >
                        <span>{t(lang, "cat.latestVersion", { tag: status.latest_tag })}</span>
                        {releaseDate && <span>· {releaseDate}</span>}
                        {status.prerelease && (
                          <span
                            className="px-2 py-0.5 rounded-full text-[10px] font-bold"
                            style={{
                              background: "rgba(167, 139, 250, 0.16)",
                              color: "var(--violet)",
                            }}
                          >
                            {t(lang, "cat.statusPrerelease")}
                          </span>
                        )}
                      </p>
                    )
                  )}
                </div>

                <div className="flex flex-wrap gap-1.5">
                  {loc.tags.map((tag) => (
                    <span
                      key={tag}
                      className="px-2.5 py-0.5 rounded-full text-[10px] font-semibold"
                      style={{
                        background: "var(--bg-canvas)",
                        color: "var(--text-secondary)",
                      }}
                    >
                      {tag}
                    </span>
                  ))}
                </div>
              </div>

              <div className="flex items-center gap-2 pt-2">
                <button
                  type="button"
                  onClick={() => handlePrimaryInstall(item, isInstalled)}
                  disabled={opBlocked || unavailable}
                  title={unavailableReason}
                  className="flex-1 py-2 px-4 rounded-2xl text-xs font-bold text-white flex items-center justify-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-50 disabled:cursor-not-allowed"
                  style={{
                    background: isInstalled
                      ? "var(--bg-surface-hover)"
                      : `linear-gradient(135deg, ${item.accent_color}, #FF6B4A)`,
                    color: isInstalled ? "var(--text-primary)" : "#fff",
                  }}
                >
                  {isBusy ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Download className="w-3.5 h-3.5" />
                  )}
                  <span>
                    {isBusy
                      ? t(lang, "cat.downloading")
                      : isInstalled
                        ? t(lang, "cat.reinstall")
                        : t(lang, "cat.install")}
                  </span>
                </button>

                <button
                  type="button"
                  onClick={async () => {
                    const dir = await api.pickFolder(
                      t(lang, "cat.pickFolderFor", { name: item.name })
                    );
                    if (dir) onInstall(item, dir);
                  }}
                  disabled={opBlocked || unavailable}
                  title={t(lang, "cat.installOtherFolder")}
                  aria-label={t(lang, "cat.installOtherFolder")}
                  className="p-2 rounded-2xl cursor-pointer hover:brightness-110 disabled:opacity-50 disabled:cursor-not-allowed"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  <FolderCog className="w-4 h-4" />
                </button>

                {item.website && (
                  <button
                    type="button"
                    onClick={() => handleOpenWebsite(item.website!)}
                    title={t(lang, "cat.openWebsite")}
                    aria-label={t(lang, "cat.openWebsite")}
                    className="p-2 rounded-2xl cursor-pointer hover:brightness-110"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    <ExternalLink className="w-4 h-4" />
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>
      )}
    </div>
  );
};
