import React from "react";
import {
  CheckCircle2,
  Download,
  ExternalLink,
  KeyRound,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { api } from "../../lib/api";
import { formatBackendError, t, type Lang } from "../../lib/i18n";
import type { MangoConfig } from "../../types/mango";

interface ArtworkSectionProps {
  lang: Lang;
  draft: MangoConfig;
  setDraft: React.Dispatch<React.SetStateAction<MangoConfig>>;
  fetchingArtwork: boolean;
  onFetchArtworkNow: (
    cfg: MangoConfig,
    force: boolean,
    provider: "auto" | "nintendo" | "steamgriddb"
  ) => void;
  onToast: (msg: string) => void;
}

/**
 * Covers and icons: the built-in Nintendo eShop source, the fetch buttons and the optional
 * SteamGridDB key.
 */
export const ArtworkSection: React.FC<ArtworkSectionProps> = ({
  lang,
  draft,
  setDraft,
  fetchingArtwork,
  onFetchArtworkNow,
  onToast,
}) => {
  const hasKey = draft.steamgriddb_api_key.trim().length > 0;

  return (
    <section className="space-y-2.5">
      <h3 className="text-sm font-bold flex items-center gap-1.5">
        <KeyRound className="w-4 h-4 text-[var(--accent-text)]" />
        <span>{t(lang, "set.sgdbTitle")}</span>
      </h3>

      <div className="rounded-2xl px-3.5 py-2.5 bg-emerald-500/10 border border-emerald-500/25 text-[var(--success)] text-xs font-semibold flex items-center gap-2">
        <CheckCircle2 className="w-4 h-4 shrink-0" />
        <span>{t(lang, "set.nintendoBuiltIn")}</span>
      </div>

      <div className="flex flex-wrap gap-2 pt-0.5">
        <button
          type="button"
          disabled={fetchingArtwork}
          onClick={() => onFetchArtworkNow(draft, false, "auto")}
          className="px-3.5 py-2 rounded-xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-40"
          style={{
            background: "var(--info-gradient)",
          }}
        >
          {fetchingArtwork ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin" />
          ) : (
            <Download className="w-3.5 h-3.5" />
          )}
          <span>
            {fetchingArtwork
              ? t(lang, "set.fetching")
              : t(lang, "set.fetchMissing")}
          </span>
        </button>

        <button
          type="button"
          disabled={fetchingArtwork}
          onClick={() => onFetchArtworkNow(draft, true, "nintendo")}
          className="px-3.5 py-2 rounded-xl text-xs font-semibold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-40"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-strong)",
            color: "var(--text-primary)",
          }}
        >
          <RefreshCw
            className={`w-3.5 h-3.5 ${fetchingArtwork ? "animate-spin" : ""}`}
          />
          <span>{t(lang, "set.fetchAllNintendo")}</span>
        </button>

        {hasKey && (
          <button
            type="button"
            disabled={fetchingArtwork}
            onClick={() => onFetchArtworkNow(draft, true, "steamgriddb")}
            className="px-3.5 py-2 rounded-xl text-xs font-semibold flex items-center gap-1.5 cursor-pointer transition-all hover:brightness-110 disabled:opacity-40"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-strong)",
              color: "var(--text-secondary)",
            }}
          >
            <RefreshCw
              className={`w-3.5 h-3.5 ${fetchingArtwork ? "animate-spin" : ""}`}
            />
            <span>{t(lang, "set.fetchAll")}</span>
          </button>
        )}
      </div>

      <div className="pt-1 space-y-1.5">
        <div className="flex items-center justify-between">
          <span
            className="text-xs font-semibold"
            style={{ color: "var(--text-secondary)" }}
          >
            {t(lang, "set.sgdbOptional")}
          </span>
          <button
            type="button"
            onClick={() =>
              api
                .openExternalUrl(
                  "https://www.steamgriddb.com/profile/preferences/api"
                )
                .catch((e) => onToast(formatBackendError(lang, e)))
            }
            className="text-xs text-[var(--info)] font-semibold flex items-center gap-1 hover:underline cursor-pointer"
          >
            <span>{t(lang, "set.sgdbGetKey")}</span>
            <ExternalLink className="w-3 h-3" />
          </button>
        </div>
        <input
          type="password"
          value={draft.steamgriddb_api_key}
          onChange={(e) =>
            setDraft({ ...draft, steamgriddb_api_key: e.target.value })
          }
          placeholder={t(lang, "set.sgdbPlaceholder")}
          className="w-full px-3.5 py-2 rounded-2xl text-xs font-mono outline-none"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        />
        <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          {t(lang, "set.sgdbAutoHint")}
        </p>
      </div>
    </section>
  );
};
