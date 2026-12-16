import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Layers,
  Download,
  ExternalLink,
  FolderCog,
  Loader2,
} from "lucide-react";
import { useConfirm } from "../hooks/useConfirm";
import { api } from "../lib/api";
import { localizeCatalogItem, t, type Lang } from "../lib/i18n";
import type { CatalogItem, CatalogItemStatus } from "../types/mango";
import { CoverArt } from "./CoverArt";

export function isUnavailable(status?: CatalogItemStatus): boolean {
  return status?.state === "not_found" || status?.state === "no_release";
}

export function formatReleaseDate(iso: string, lang: Lang): string | null {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  return d.toLocaleDateString(lang === "en" ? "en-GB" : "fr-FR", {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

/** The install button, in its project's colours, and plain to reinstall; its class while it asks. */
export const ASKING = "bg-amber-500 text-black";
export function installButtonStyle(
  accent: string,
  installed: boolean,
  asking: boolean
): React.CSSProperties | undefined {
  if (asking) return undefined;
  return installed
    ? { background: "var(--bg-surface-hover)", color: "var(--text-primary)" }
    : { background: `linear-gradient(135deg, ${accent}, var(--accent-solid))`, color: "#fff" };
}

interface CatalogTileProps {
  lang: Lang;
  /** The game whose sheet X opens, from the controller or the keyboard. */
  navKey: string;
  item: CatalogItem;
  status?: CatalogItemStatus;
  installed: boolean;
  installing: boolean;
  blocked: boolean;
  onInstall: () => void;
  onInstallElsewhere: () => void;
  onOpenWebsite: () => void;
  /** Several projects of the same game: the tile opens the choice sheet instead. */
  variants?: {
    count: number;
    /** "Longshot installed", "2 versions installed"... when some are installed. */
    installedLabel?: string;
    onChoose: () => void;
  };
}

/** One catalog project as a square eShop-style tile, matching the library tiles. */
export const CatalogTile: React.FC<CatalogTileProps> = ({
  lang,
  navKey,
  item,
  status,
  installed,
  installing,
  blocked,
  onInstall,
  onInstallElsewhere,
  onOpenWebsite,
  variants,
}) => {
  const [coverFailed, setCoverFailed] = useState(false);
  useEffect(() => setCoverFailed(false), [item.cover_url]);
  // Downloaded again and laid over the game: not on a single press
  const { armed, press } = useConfirm();

  const loc = localizeCatalogItem(lang, item);
  const unavailable = isUnavailable(status);
  const notFound = status?.state === "not_found";
  const unavailableReason = unavailable
    ? t(lang, notFound ? "cat.unavailableNotFound" : "cat.unavailableNoRelease")
    : undefined;
  const releaseDate = status?.published_at
    ? formatReleaseDate(status.published_at, lang)
    : null;
  const showCover = Boolean(item.cover_url) && !coverFailed;
  const details = [loc.description, loc.tags.join(" · ")].filter(Boolean).join("\n");
  const initials = item.name
    .replace(/^The Legend of Zelda:\s*/i, "")
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() || "")
    .join("");

  let badge: React.ReactNode = null;
  if (unavailable) {
    badge = (
      <span
        className="px-2 py-0.5 rounded-full text-[10px] font-bold flex items-center gap-1 shadow-lg"
        style={{
          background: notFound ? "var(--danger-solid)" : "var(--warning-solid)",
          color: "#fff",
        }}
      >
        <AlertTriangle className="w-3 h-3" />
        {t(lang, notFound ? "cat.statusNotFound" : "cat.statusNoRelease")}
      </span>
    );
  } else if (variants) {
    badge = (
      <span className="px-2 py-0.5 rounded-full text-[10px] font-bold flex items-center gap-1 shadow-lg bg-black/60 text-white backdrop-blur-md">
        <Layers className="w-3 h-3" />
        {t(lang, "cat.versionsCount", { count: variants.count })}
      </span>
    );
  } else if (installed) {
    badge = (
      <span
        className="px-2 py-0.5 rounded-full text-[10px] font-bold flex items-center gap-1 shadow-lg"
        style={{ background: "var(--success-solid)", color: "#fff" }}
      >
        <CheckCircle2 className="w-3 h-3" />
        {t(lang, "cat.installed")}
      </span>
    );
  } else if (status?.prerelease) {
    badge = (
      <span className="px-2 py-0.5 rounded-full text-[10px] font-bold shadow-lg bg-violet-600 text-white">
        {t(lang, "cat.statusPrerelease")}
      </span>
    );
  }

  return (
    <div
      // One stop for the controller, on the main button (lib/gridNav.ts)
      data-nav-tile=""
      data-nav-key={navKey}
      tabIndex={-1}
      className="flex flex-col gap-2.5 min-w-0"
      style={{ opacity: unavailable ? 0.55 : 1 }}
    >
      {/* Square cover, like the library tiles */}
      <div
        data-nav-cover=""
        className="relative w-full aspect-square rounded-[22px] select-none tile-idle"
        style={{
          background: `linear-gradient(145deg, ${item.accent_color}33 0%, var(--bg-surface) 100%)`,
        }}
        title={details || undefined}
      >
        <div className="absolute inset-0 rounded-[inherit] overflow-hidden">
          {showCover ? (
            // Loaded right away, not lazily: one visit keeps every cover for offline use
            <CoverArt
              sources={[api.thumbUrl(item.cover_url!)]}
              alt={item.name}
              remote
              onError={() => setCoverFailed(true)}
            />
          ) : (
            <div
              className="w-full h-full flex flex-col justify-end p-4 relative overflow-hidden"
              style={{
                background: `linear-gradient(145deg, ${item.accent_color} 0%, #141821 100%)`,
              }}
            >
              <div
                className="absolute -right-8 -top-8 w-32 h-32 rounded-full opacity-25 blur-xl"
                style={{ background: "#ffffff" }}
              />
              <div className="text-4xl font-black tracking-tighter text-white/25">
                {initials}
              </div>
              <div className="text-sm font-extrabold leading-snug text-white drop-shadow-sm line-clamp-2">
                {item.name}
              </div>
            </div>
          )}

          <div className="absolute inset-x-0 top-0 h-14 bg-gradient-to-b from-black/55 to-transparent pointer-events-none" />
          <span className="absolute top-2.5 left-2.5 px-2 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider bg-black/55 text-white backdrop-blur-md">
            {item.platform}
          </span>
          {badge && <div className="absolute top-2.5 right-2.5">{badge}</div>}
        </div>
      </div>

      {/* Title, project, version (uniform min-height stabilizes virtual grid row height) */}
      <div className="px-0.5 min-w-0 min-h-[56px]">
        <div className="text-sm font-bold leading-snug line-clamp-2" title={item.name}>
          {item.name}
        </div>
        <div
          className="text-[11px] font-semibold truncate mt-0.5"
          style={{ color: "var(--text-secondary)" }}
          title={variants ? undefined : item.project_name}
        >
          {variants
            ? t(lang, "cat.versionsAvailable", { count: variants.count })
            : item.project_name}
        </div>
        {variants ? (
          variants.installedLabel && (
            <div
              className="text-[11px] font-semibold truncate mt-0.5 flex items-center gap-1"
              style={{ color: "var(--success)" }}
              title={variants.installedLabel}
            >
              <CheckCircle2 className="w-3 h-3 shrink-0" />
              <span className="truncate">
                {variants.installedLabel}
              </span>
            </div>
          )
        ) : unavailable ? (
          <div
            className="text-[11px] font-semibold leading-snug truncate mt-0.5"
            style={{ color: notFound ? "var(--danger)" : "var(--warning)" }}
            title={unavailableReason}
          >
            {unavailableReason}
          </div>
        ) : (
          status?.latest_tag && (
            <div
              className="text-[11px] tabular-nums truncate mt-0.5"
              style={{ color: "var(--text-muted)" }}
            >
              {status.latest_tag}
              {releaseDate ? ` · ${releaseDate}` : ""}
            </div>
          )
        )}
      </div>

      {/* Actions */}
      {variants ? (
        <div className="flex items-center mt-auto">
          <button
            type="button"
            data-nav-main=""
            onClick={variants.onChoose}
            className="flex-1 min-w-0 py-1.5 px-3 rounded-2xl text-[11px] font-bold flex items-center justify-center gap-1.5 cursor-pointer transition-all hover:brightness-110"
            style={{
              background: `linear-gradient(135deg, ${item.accent_color}, var(--accent-solid))`,
              color: "#fff",
            }}
          >
            <Layers className="w-3.5 h-3.5 shrink-0" />
            <span className="truncate">{t(lang, "cat.chooseVersion")}</span>
          </button>
        </div>
      ) : (
      <div className="flex items-center gap-1.5 mt-auto">
        <button
          type="button"
          data-nav-main=""
          onClick={() => (installed ? press(item.id, onInstall) : onInstall())}
          disabled={blocked || unavailable}
          title={unavailableReason}
          className={`flex-1 min-w-0 py-1.5 px-3 rounded-2xl text-[11px] font-bold flex items-center justify-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-50 disabled:cursor-not-allowed ${
            armed !== null ? ASKING : ""
          }`}
          style={installButtonStyle(item.accent_color, installed, armed !== null)}
        >
          {installing ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
          ) : (
            <Download className="w-3.5 h-3.5 shrink-0" />
          )}
          <span className="truncate">
            {installing
              ? t(lang, "cat.downloading")
              : armed !== null
                ? t(lang, "cat.reinstallConfirm")
                : installed
                  ? t(lang, "cat.reinstall")
                  : t(lang, "cat.install")}
          </span>
        </button>
        <button
          type="button"
          onClick={onInstallElsewhere}
          disabled={blocked || unavailable}
          title={t(lang, "cat.installOtherFolder")}
          aria-label={t(lang, "cat.installOtherFolder")}
          className="p-1.5 rounded-2xl cursor-pointer hover:brightness-110 disabled:opacity-50 disabled:cursor-not-allowed shrink-0"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          <FolderCog className="w-4 h-4" />
        </button>
        {item.website && (
          <button
            type="button"
            onClick={onOpenWebsite}
            title={t(lang, "cat.openWebsite")}
            aria-label={t(lang, "cat.openWebsite")}
            className="p-1.5 rounded-2xl cursor-pointer hover:brightness-110 shrink-0"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            <ExternalLink className="w-4 h-4" />
          </button>
        )}
      </div>
      )}
    </div>
  );
};
