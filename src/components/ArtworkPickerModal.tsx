import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Check,
  Image as ImageIcon,
  Loader2,
  MonitorUp,
  Search,
  Sparkles,
  Upload,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameEntry, SteamGridAsset, SteamGridGame } from "../types/mango";

interface ArtworkPickerModalProps {
  game: GameEntry;
  lang: Lang;
  hasApiKey: boolean;
  onClose: () => void;
  onGameUpdated: (updated: GameEntry) => void;
  onOpenSettings: () => void;
}

export const ArtworkPickerModal: React.FC<ArtworkPickerModalProps> = ({
  game,
  lang,
  hasApiKey,
  onClose,
  onGameUpdated,
  onOpenSettings,
}) => {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  useDialog(dialogRef);
  const searchSeqRef = useRef(0);

  const [source, setSource] = useState<"nintendo" | "steamgriddb">("nintendo");
  const [query, setQuery] = useState(game.name);
  const [games, setGames] = useState<SteamGridGame[]>([]);
  const [assets, setAssets] = useState<SteamGridAsset[]>([]);
  const [loading, setLoading] = useState(false);
  const [applyingUrl, setApplyingUrl] = useState<string | null>(null);
  // Apart from the search: a site slow to answer kept the player from their own picture
  const [importing, setImporting] = useState(false);
  const [shortcutStatus, setShortcutStatus] = useState<string | null>(null);
  const [roundedIcon, setRoundedIcon] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const runSearch = useCallback(
    async (searchText: string, src: "nintendo" | "steamgriddb") => {
      if (!searchText.trim()) return;
      const seq = ++searchSeqRef.current;
      setLoading(true);
      setError(null);
      setAssets([]);
      setGames([]);
      try {
        if (src === "nintendo") {
          const imgs = await api.nintendoSearchArtwork(
            searchText.trim(),
            game.platform
          );
          if (seq !== searchSeqRef.current) return;
          setAssets(imgs);
          if (imgs.length === 0) {
            setError(t(lang, "art.noResults"));
          }
        } else {
          const found = await api.sgdbSearchGames(searchText.trim());
          if (seq !== searchSeqRef.current) return;
          setGames(found);
          if (found.length > 0) {
            const imgs = await api.sgdbGetArtwork(found[0].id);
            if (seq !== searchSeqRef.current) return;
            setAssets(imgs);
            if (imgs.length === 0) {
              setError(t(lang, "art.noResults"));
            }
          } else {
            setError(t(lang, "art.noResults"));
          }
        }
      } catch (err) {
        if (seq !== searchSeqRef.current) return;
        setError(formatBackendError(lang, err));
      } finally {
        if (seq === searchSeqRef.current) {
          setLoading(false);
        }
      }
    },
    [lang, game.platform]
  );

  // Auto-search official Nintendo eShop covers on open (zero API key needed!)
  useEffect(() => {
    if (source === "nintendo" && game.name.trim()) {
      runSearch(query, "nintendo");
    } else if (source === "steamgriddb" && hasApiKey && query.trim()) {
      runSearch(query, "steamgriddb");
    } else {
      // Nothing to search with: the other source's covers do not stay
      searchSeqRef.current++;
      setGames([]);
      setAssets([]);
      setError(null);
      setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, game.id]);

  const handleSearch = async (e?: React.FormEvent) => {
    e?.preventDefault();
    await runSearch(query, source);
  };

  const handlePickGame = async (g: SteamGridGame) => {
    const seq = ++searchSeqRef.current;
    sounds.tick();
    setLoading(true);
    setError(null);
    try {
      const imgs = await api.sgdbGetArtwork(g.id);
      if (seq !== searchSeqRef.current) return;
      setAssets(imgs);
    } catch (err) {
      if (seq !== searchSeqRef.current) return;
      setError(formatBackendError(lang, err));
    } finally {
      if (seq === searchSeqRef.current) {
        setLoading(false);
      }
    }
  };

  const handleApplyUrl = async (url: string) => {
    if (applyingUrl) return;
    setApplyingUrl(url);
    setError(null);
    try {
      const updated = await api.applyArtworkUrl(game.id, url);
      sounds.confirm();
      onGameUpdated(updated);
    } catch (err) {
      setError(formatBackendError(lang, err));
    } finally {
      setApplyingUrl(null);
    }
  };

  const handlePickLocal = async () => {
    const file = await api.pickFile(t(lang, "art.pickLocalTitle"), [
      "png",
      "jpg",
      "jpeg",
      "webp",
      "ico",
    ]);
    if (!file) return;
    setImporting(true);
    setError(null);
    try {
      const updated = await api.applyArtworkFile(game.id, file);
      sounds.confirm();
      onGameUpdated(updated);
    } catch (err) {
      setError(formatBackendError(lang, err));
    } finally {
      setImporting(false);
    }
  };

  const handleCreateShortcut = async () => {
    setError(null);
    setShortcutStatus(null);
    try {
      const path = await api.createShortcut(game.id, roundedIcon);
      sounds.confirm();
      setShortcutStatus(t(lang, "art.shortcutCreated", { path }));
    } catch (err) {
      setError(formatBackendError(lang, err));
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-6 bg-black/65 backdrop-blur-sm"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="artwork-modal-title"
        tabIndex={-1}
        className="w-full max-w-3xl max-h-[85vh] rounded-3xl overflow-hidden flex flex-col animate-modal shadow-2xl"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div
          className="px-6 py-4 flex items-center justify-between"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-3">
            <div
              className="w-9 h-9 rounded-2xl flex items-center justify-center"
              style={{
                background: `${game.accent_color}26`,
                color: game.accent_color,
              }}
            >
              <ImageIcon className="w-5 h-5" />
            </div>
            <div>
              <h2 id="artwork-modal-title" className="font-bold text-base">
                {t(lang, "art.title")}
              </h2>
              <p className="text-xs" style={{ color: "var(--text-muted)" }}>
                {t(lang, "art.subtitle", { name: game.name })}
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            title={t(lang, "common.close")}
            aria-label={t(lang, "common.close")}
            className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Actions Bar */}
        <div
          className="px-6 py-3.5 flex flex-wrap items-center gap-3"
          style={{
            background: "var(--bg-canvas)",
            borderBottom: "1px solid var(--border-subtle)",
          }}
        >
          <button
            type="button"
            onClick={handlePickLocal}
            disabled={importing || Boolean(applyingUrl)}
            className="px-4 py-2 rounded-full text-xs font-bold flex items-center gap-2 cursor-pointer transition-all hover:brightness-110 disabled:opacity-50"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-strong)",
            }}
          >
            {importing ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Upload className="w-3.5 h-3.5" />
            )}
            <span>{t(lang, "art.importLocal")}</span>
          </button>

          <button
            onClick={handleCreateShortcut}
            className="px-4 py-2 rounded-full text-xs font-bold text-white flex items-center gap-2 cursor-pointer transition-all hover:brightness-110"
            style={{
              background: "var(--info-gradient)",
            }}
          >
            <MonitorUp className="w-3.5 h-3.5" />
            <span>{t(lang, "art.createShortcut")}</span>
          </button>

          <label className="flex items-center gap-2 text-xs cursor-pointer ml-auto">
            <input
              type="checkbox"
              checked={roundedIcon}
              onChange={(e) => setRoundedIcon(e.target.checked)}
              className="accent-[#FF6B4A]"
            />
            <span style={{ color: "var(--text-secondary)" }}>
              {t(lang, "art.roundedCorners")}
            </span>
          </label>
        </div>

        {shortcutStatus && (
          <div className="mx-6 mt-3 px-4 py-2.5 rounded-2xl bg-emerald-500/15 border border-emerald-500/30 text-[var(--success)] text-xs font-semibold flex items-center gap-2 select-text">
            <Check className="w-4 h-4 shrink-0" />
            <span className="truncate">{shortcutStatus}</span>
          </div>
        )}

        {/* Online Artwork Search (Nintendo eShop Keyless + SteamGridDB) */}
        <div className="p-6 overflow-y-auto mango-scroll flex-1 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-sm font-bold">
              <Sparkles className="w-4 h-4 text-[var(--accent-text)]" />
              <span>{t(lang, "art.sgdbTitle")}</span>
            </div>

            <div
              className="flex p-1 rounded-full gap-1"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {(
                [
                  { id: "nintendo", label: t(lang, "art.sourceNintendo") },
                  { id: "steamgriddb", label: t(lang, "art.sourceSgdb") },
                ] as const
              ).map((src) => (
                <button
                  key={src.id}
                  onClick={() => {
                    sounds.tick();
                    setSource(src.id);
                  }}
                  className="px-3 py-1 rounded-full text-xs font-bold cursor-pointer transition-all"
                  style={
                    source === src.id
                      ? { background: "var(--accent-solid)", color: "#fff" }
                      : { color: "var(--text-secondary)" }
                  }
                >
                  {src.label}
                </button>
              ))}
            </div>
          </div>

          {source === "steamgriddb" && !hasApiKey && (
            <div
              className="rounded-2xl px-4 py-3 text-xs flex items-center justify-between"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <span style={{ color: "var(--text-secondary)" }}>
                {t(lang, "err.noApiKey")}
              </span>
              <button
                onClick={() => {
                  onClose();
                  onOpenSettings();
                }}
                className="font-semibold text-[var(--info)] hover:underline cursor-pointer"
              >
                {t(lang, "art.addApiKey")}
              </button>
            </div>
          )}

          <form onSubmit={handleSearch} className="flex gap-2">
            <div className="relative flex-1">
              <Search
                className="w-4 h-4 absolute left-3.5 top-1/2 -translate-y-1/2"
                style={{ color: "var(--text-muted)" }}
              />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={t(lang, "art.searchPlaceholder")}
                className="w-full pl-10 pr-4 py-2 rounded-2xl text-sm outline-none"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                  color: "var(--text-primary)",
                }}
              />
            </div>
            <button
              type="submit"
              disabled={loading}
              className="px-5 py-2 rounded-2xl text-sm font-bold text-white cursor-pointer disabled:opacity-50"
              style={{
                background:
                  "var(--accent-gradient)",
              }}
            >
              {loading ? (
                <Loader2 className="w-4 h-4 animate-spin" />
              ) : (
                t(lang, "art.searchBtn")
              )}
            </button>
          </form>

          {error && (
            <div className="text-xs text-[var(--danger)] bg-red-500/10 border border-red-500/20 rounded-2xl px-4 py-3 select-text">
              {error}
            </div>
          )}

          {games.length > 1 && (
            <div className="flex flex-wrap gap-1.5">
              {games.slice(0, 6).map((g) => (
                <button
                  key={g.id}
                  onClick={() => handlePickGame(g)}
                  className="px-3 py-1 rounded-full text-xs font-semibold cursor-pointer hover:brightness-110"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  {g.name}
                </button>
              ))}
            </div>
          )}

          {assets.length > 0 && (
            <div className="grid grid-cols-3 sm:grid-cols-4 gap-3 pt-1">
              {assets.map((asset) => {
                const busy = applyingUrl === asset.url;
                const anyApplying = importing || Boolean(applyingUrl);
                return (
                  <button
                    type="button"
                    key={asset.id + asset.url}
                    onClick={() => handleApplyUrl(asset.url)}
                    disabled={anyApplying}
                    aria-label={`${t(lang, "art.apply")} (${asset.style || `${asset.width}×${asset.height}`})`}
                    className="group relative aspect-square rounded-2xl overflow-hidden cursor-pointer transition-transform hover:scale-[1.03] disabled:opacity-60"
                    style={{
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <img
                      src={api.thumbUrl(asset.thumb)}
                      alt=""
                      onError={(e) => {
                        // Its name is enough, without the sign of a broken picture
                        e.currentTarget.style.visibility = "hidden";
                      }}
                      className="w-full h-full object-cover"
                    />
                    <div
                      className={`absolute inset-0 bg-black/55 ${
                        busy
                          ? "opacity-100"
                          : "opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100"
                      } transition-opacity flex flex-col items-center justify-center gap-1 text-white p-2 text-center`}
                    >
                      {busy ? (
                        <Loader2 className="w-6 h-6 animate-spin" />
                      ) : (
                        <>
                          <span className="text-xs font-bold">
                            {t(lang, "art.apply")}
                          </span>
                          <span className="text-[10px] opacity-85 line-clamp-2">
                            {asset.style || `${asset.width}×${asset.height}`}
                          </span>
                        </>
                      )}
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
