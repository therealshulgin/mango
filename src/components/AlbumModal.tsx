import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronLeft,
  ChevronRight,
  Copy,
  FolderOpen,
  Images,
  Loader2,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react";
import { api, formatBytes } from "../lib/api";
import { isDeliberateConfirm } from "../lib/confirm";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { ScreenshotItem } from "../types/mango";

interface AlbumModalProps {
  lang: Lang;
  onClose: () => void;
  onToast: (msg: string) => void;
}

function parentDirOf(p: string): string {
  const norm = p.replace(/\\/g, "/");
  const idx = norm.lastIndexOf("/");
  if (idx <= 0) return p;
  const dir = p.slice(0, idx);
  return dir.endsWith(":") ? `${dir}\\` : dir;
}

const ShotThumb: React.FC<{ shot: ScreenshotItem; onClick: () => void }> = ({
  shot,
  onClick,
}) => {
  const [src, setSrc] = useState<string>(() => api.thumbUrl(shot.path));
  const [fallbackUsed, setFallbackUsed] = useState(false);
  const pathRef = useRef(shot.path);
  pathRef.current = shot.path;

  useEffect(() => {
    setSrc(api.thumbUrl(shot.path));
    setFallbackUsed(false);
  }, [shot.path]);

  const handleError = () => {
    if (fallbackUsed) return;
    setFallbackUsed(true);
    const requestedPath = shot.path;
    api
      .readImageDataUrl(requestedPath)
      .then((dataUrl) => {
        if (pathRef.current === requestedPath) setSrc(dataUrl);
      })
      .catch(() => {
        if (pathRef.current === requestedPath) setSrc("");
      });
  };

  return (
    <button
      type="button"
      data-album-shot="true"
      onClick={onClick}
      className="group relative aspect-video rounded-2xl overflow-hidden cursor-pointer transition-all hover:scale-[1.02] focus:outline-none focus:ring-2 focus:ring-[#38BDF8]"
      style={{
        background: "var(--bg-canvas)",
        border: "1px solid var(--border-subtle)",
      }}
    >
      {src ? (
        <img
          src={src}
          alt={shot.game_name || shot.file_name}
          loading="lazy"
          draggable={false}
          onError={handleError}
          className="w-full h-full object-cover"
        />
      ) : (
        <div className="w-full h-full flex items-center justify-center opacity-40">
          <Images className="w-6 h-6" />
        </div>
      )}
      <div className="absolute inset-x-0 bottom-0 p-2 bg-gradient-to-t from-black/80 via-black/40 to-transparent text-left">
        <div className="text-[11px] font-bold text-white truncate">
          {shot.game_name || shot.source}
        </div>
        {shot.platform && (
          <div className="text-[10px] text-white/75 truncate">{shot.platform}</div>
        )}
      </div>
    </button>
  );
};

/** Switch-style Screenshot Album gathering captures across emulators and recomps. */
export const AlbumModal: React.FC<AlbumModalProps> = ({ lang, onClose, onToast }) => {
  const panelRef = useRef<HTMLDivElement | null>(null);

  const [shots, setShots] = useState<ScreenshotItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState<string>("all");
  const [viewerIdx, setViewerIdx] = useState<number | null>(null);
  const [viewerSrc, setViewerSrc] = useState<string>("");
  const [copying, setCopying] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const deleteArmedAtRef = useRef(0);
  const loadSeqRef = useRef(0);
  const dataUrlCacheRef = useRef<Map<string, string>>(new Map());

  const fetchDataUrlCached = useCallback(async (imgPath: string): Promise<string> => {
    const cache = dataUrlCacheRef.current;
    const hit = cache.get(imgPath);
    if (hit) {
      // Refresh LRU recency
      cache.delete(imgPath);
      cache.set(imgPath, hit);
      return hit;
    }
    const url = await api.readImageDataUrl(imgPath);
    cache.set(imgPath, url);
    if (cache.size > 24) {
      const oldest = cache.keys().next().value;
      if (oldest) cache.delete(oldest);
    }
    return url;
  }, []);

  const load = useCallback(async () => {
    const seq = ++loadSeqRef.current;
    setLoading(true);
    try {
      const list = await api.listScreenshots();
      if (seq === loadSeqRef.current) setShots(list);
    } catch (e) {
      if (seq === loadSeqRef.current) onToast(formatBackendError(lang, e));
    } finally {
      if (seq === loadSeqRef.current) setLoading(false);
    }
  }, [lang, onToast]);

  useEffect(() => {
    void load();
  }, [load]);

  const filterGroups = useMemo(() => {
    const counts = new Map<string, number>();
    for (const s of shots) {
      const key = s.game_name || s.source;
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return Array.from(counts.entries()).sort((a, b) => b[1] - a[1]);
  }, [shots]);

  const filtered = useMemo(() => {
    if (filter === "all") return shots;
    return shots.filter((s) => (s.game_name || s.source) === filter);
  }, [shots, filter]);

  useEffect(() => {
    if (filter !== "all" && !filterGroups.some(([k]) => k === filter)) {
      setFilter("all");
    }
  }, [filter, filterGroups]);

  const activeShot =
    viewerIdx !== null && viewerIdx >= 0 && viewerIdx < filtered.length
      ? filtered[viewerIdx]
      : null;

  useDialog(panelRef, {
    onBack: () => {
      if (viewerIdx === null) return false;
      sounds.back();
      setViewerIdx(null);
      return true;
    },
    onDirection: (dir) => {
      if (viewerIdx === null) return false;
      if (dir === "left") {
        if (viewerIdx > 0) {
          sounds.tick();
          setViewerIdx(viewerIdx - 1);
        }
        return true;
      }
      if (dir === "right") {
        if (viewerIdx < filtered.length - 1) {
          sounds.tick();
          setViewerIdx(viewerIdx + 1);
        }
        return true;
      }
      return false;
    },
  });

  // Always load the full-res lightbox via IPC data URL with cancellation + ±1 neighbor preload
  // so stepping through captures feels instantaneous and never triggers asset:// 403s.
  useEffect(() => {
    setConfirmDelete(false);
    if (!activeShot) {
      setViewerSrc("");
      return;
    }
    let cancelled = false;
    const cached = dataUrlCacheRef.current.get(activeShot.path);
    if (cached) {
      // Refresh LRU recency on hit so frequently revisited captures stay warm
      dataUrlCacheRef.current.delete(activeShot.path);
      dataUrlCacheRef.current.set(activeShot.path, cached);
      setViewerSrc(cached);
    } else {
      setViewerSrc("");
      fetchDataUrlCached(activeShot.path)
        .then((dataUrl) => {
          if (!cancelled) setViewerSrc(dataUrl);
        })
        .catch(() => {
          if (!cancelled) setViewerSrc("");
        });
    }
    if (viewerIdx !== null) {
      const neighbors = [filtered[viewerIdx - 1], filtered[viewerIdx + 1]];
      for (const n of neighbors) {
        if (n && !dataUrlCacheRef.current.has(n.path)) {
          void fetchDataUrlCached(n.path).catch(() => {});
        }
      }
    }
    return () => {
      cancelled = true;
    };
  }, [activeShot, viewerIdx, filtered, fetchDataUrlCached]);

  const handleCopyActive = async () => {
    if (!viewerSrc || copying) return;
    setCopying(true);
    try {
      // Pass a Promise<Blob> synchronously to ClipboardItem so WebKitGTK / Chromium keeps the
      // user activation gesture alive while encoding non-PNG screenshots to PNG.
      const pngBlobPromise = (async (): Promise<Blob> => {
        const pngPrefix = "data:image/png;base64,";
        if (viewerSrc.startsWith(pngPrefix)) {
          const binary = atob(viewerSrc.slice(pngPrefix.length));
          const bytes = new Uint8Array(binary.length);
          for (let i = 0; i < binary.length; i++) {
            bytes[i] = binary.charCodeAt(i);
          }
          return new Blob([bytes], { type: "image/png" });
        }
        const img = new Image();
        await new Promise<void>((resolve, reject) => {
          img.onload = () => resolve();
          img.onerror = () => reject(new Error("decode failed"));
          img.src = viewerSrc;
        });
        const canvas = document.createElement("canvas");
        canvas.width = img.naturalWidth || img.width;
        canvas.height = img.naturalHeight || img.height;
        const ctx = canvas.getContext("2d");
        if (!ctx) throw new Error("canvas unavailable");
        ctx.drawImage(img, 0, 0);
        return await new Promise<Blob>((resolve, reject) => {
          canvas.toBlob(
            (b) => (b ? resolve(b) : reject(new Error("png encode failed"))),
            "image/png"
          );
        });
      })();
      await navigator.clipboard.write([new ClipboardItem({ "image/png": pngBlobPromise })]);
      sounds.confirm();
      onToast(t(lang, "album.copied"));
    } catch {
      onToast(t(lang, "album.copyFailed"));
    } finally {
      setCopying(false);
    }
  };

  useEffect(() => {
    if (viewerIdx === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        setViewerIdx((i) => (i !== null && i > 0 ? i - 1 : i));
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        setViewerIdx((i) =>
          i !== null && i < filtered.length - 1 ? i + 1 : i
        );
      } else if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setViewerIdx(null);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [viewerIdx, filtered.length]);

  const handleDeleteActive = async () => {
    if (!activeShot) return;
    if (!confirmDelete) {
      sounds.tick();
      deleteArmedAtRef.current = Date.now();
      setConfirmDelete(true);
      return;
    }
    if (!isDeliberateConfirm(deleteArmedAtRef.current)) return;
    setConfirmDelete(false);
    try {
      await api.deleteScreenshot(activeShot.path);
      sounds.back();
      const removedPath = activeShot.path;
      dataUrlCacheRef.current.delete(removedPath);
      setShots((prev) => prev.filter((s) => s.path !== removedPath));
      setViewerIdx(null);
      onToast(t(lang, "album.deleted"));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    }
  };

  const formatDate = (iso?: string | null) => {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    return d.toLocaleString(lang === "en" ? "en-US" : "fr-FR", {
      dateStyle: "medium",
      timeStyle: "short",
    });
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="album-modal-title"
        data-album-modal="true"
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[860px] max-h-[86vh] rounded-[28px] flex flex-col overflow-hidden shadow-2xl animate-fade-up"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
      >
        {/* Header */}
        <div
          className="px-6 py-4 flex items-center justify-between gap-3 shrink-0"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-2.5">
            <div
              className="w-9 h-9 rounded-2xl flex items-center justify-center text-white"
              style={{
                background: "linear-gradient(135deg, #0EA5E9 0%, #38BDF8 100%)",
              }}
            >
              <Images className="w-4 h-4" />
            </div>
            <div>
              <h2 id="album-modal-title" className="text-base font-extrabold tracking-tight">
                {t(lang, "album.title")}
                {shots.length > 0 && (
                  <span
                    className="ml-2 text-xs font-semibold tabular-nums"
                    style={{ color: "var(--text-muted)" }}
                  >
                    ({shots.length})
                  </span>
                )}
              </h2>
              <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                {t(lang, "album.subtitle")}
              </p>
            </div>
          </div>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                sounds.tick();
                void load();
              }}
              disabled={loading}
              title={t(lang, "diag.refresh")}
              className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
            >
              <RefreshCw className={`w-4 h-4 ${loading ? "animate-spin" : ""}`} />
            </button>
            <button
              type="button"
              onClick={onClose}
              aria-label={t(lang, "common.close")}
              className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Lightbox view or Gallery grid */}
        {activeShot ? (
          <div className="flex-1 flex flex-col min-h-0 p-5 gap-4 overflow-y-auto">
            <div className="relative flex-1 min-h-[260px] rounded-2xl overflow-hidden bg-black/90 flex items-center justify-center">
              {viewerSrc ? (
                <img
                  src={viewerSrc}
                  alt={activeShot.game_name || activeShot.file_name}
                  className="max-h-[56vh] max-w-full object-contain"
                />
              ) : (
                <Loader2 className="w-6 h-6 animate-spin text-white/60" />
              )}
              {viewerIdx !== null && viewerIdx > 0 && (
                <button
                  type="button"
                  onClick={() => {
                    sounds.tick();
                    setViewerIdx(viewerIdx - 1);
                  }}
                  aria-label={t(lang, "album.prev")}
                  className="absolute left-3 top-1/2 -translate-y-1/2 p-2.5 rounded-full bg-black/60 text-white hover:bg-black/80 cursor-pointer"
                >
                  <ChevronLeft className="w-5 h-5" />
                </button>
              )}
              {viewerIdx !== null && viewerIdx < filtered.length - 1 && (
                <button
                  type="button"
                  onClick={() => {
                    sounds.tick();
                    setViewerIdx(viewerIdx + 1);
                  }}
                  aria-label={t(lang, "album.next")}
                  className="absolute right-3 top-1/2 -translate-y-1/2 p-2.5 rounded-full bg-black/60 text-white hover:bg-black/80 cursor-pointer"
                >
                  <ChevronRight className="w-5 h-5" />
                </button>
              )}
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="min-w-0">
                <div className="text-sm font-extrabold truncate">
                  {activeShot.game_name || activeShot.source}
                </div>
                <div
                  className="text-[11px] flex flex-wrap items-center gap-2"
                  style={{ color: "var(--text-muted)" }}
                >
                  {activeShot.platform && <span>{activeShot.platform}</span>}
                  <span>{activeShot.file_name}</span>
                  <span>·</span>
                  <span>{formatBytes(activeShot.size_bytes, lang)}</span>
                  {activeShot.modified_at && (
                    <>
                      <span>·</span>
                      <span>{formatDate(activeShot.modified_at)}</span>
                    </>
                  )}
                </div>
              </div>

              <div className="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  data-nav-start="true"
                  onClick={() => {
                    sounds.back();
                    setViewerIdx(null);
                  }}
                  className="px-3 py-1.5 rounded-xl text-xs font-bold cursor-pointer"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  {t(lang, "album.backToGrid")}
                </button>
                <button
                  type="button"
                  data-album-copy="true"
                  disabled={!viewerSrc || copying}
                  onClick={() => void handleCopyActive()}
                  className="px-3 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <Copy className="w-3.5 h-3.5 text-[var(--info)]" />
                  <span>{t(lang, "album.copy")}</span>
                </button>
                <button
                  type="button"
                  onClick={() =>
                    api
                      .openFolder(parentDirOf(activeShot.path))
                      .catch((e) => onToast(formatBackendError(lang, e)))
                  }
                  className="px-3 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <FolderOpen className="w-3.5 h-3.5 text-[var(--warning)]" />
                  <span>{t(lang, "home.dockFolder")}</span>
                </button>
                <button
                  type="button"
                  onClick={handleDeleteActive}
                  className={`px-3 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer ${
                    confirmDelete
                      ? "bg-red-600 text-white"
                      : "text-[var(--danger)] hover:bg-red-500/15"
                  }`}
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>
                    {confirmDelete
                      ? t(lang, "mods.deleteConfirm")
                      : t(lang, "drawer.removeBtn")}
                  </span>
                </button>
              </div>
            </div>
          </div>
        ) : (
          <div className="p-6 overflow-y-auto space-y-4 flex-1">
            {filterGroups.length > 1 && (
              <div className="flex flex-wrap gap-1.5">
                <button
                  type="button"
                  onClick={() => {
                    sounds.tick();
                    setFilter("all");
                  }}
                  className="px-3 py-1 rounded-full text-xs font-bold cursor-pointer"
                  style={
                    filter === "all"
                      ? { background: "#0EA5E9", color: "#fff" }
                      : {
                          background: "var(--bg-canvas)",
                          color: "var(--text-secondary)",
                          border: "1px solid var(--border-subtle)",
                        }
                  }
                >
                  {t(lang, "cat.all")} ({shots.length})
                </button>
                {filterGroups.map(([name, count]) => (
                  <button
                    key={name}
                    type="button"
                    onClick={() => {
                      sounds.tick();
                      setFilter(name);
                    }}
                    className="px-3 py-1 rounded-full text-xs font-bold cursor-pointer max-w-[190px] truncate"
                    style={
                      filter === name
                        ? { background: "#0EA5E9", color: "#fff" }
                        : {
                            background: "var(--bg-canvas)",
                            color: "var(--text-secondary)",
                            border: "1px solid var(--border-subtle)",
                          }
                    }
                  >
                    {name} ({count})
                  </button>
                ))}
              </div>
            )}

            {loading ? (
              <div className="py-16 flex items-center justify-center gap-2 text-xs opacity-70">
                <Loader2 className="w-4 h-4 animate-spin" />
                <span>{t(lang, "album.loading")}</span>
              </div>
            ) : filtered.length === 0 ? (
              <div
                className="rounded-2xl p-10 text-center space-y-2"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px dashed var(--border-strong)",
                }}
              >
                <Images className="w-8 h-8 mx-auto opacity-40 text-[#38BDF8]" />
                <div className="text-sm font-bold">{t(lang, "album.emptyTitle")}</div>
                <p
                  className="text-xs max-w-md mx-auto leading-relaxed"
                  style={{ color: "var(--text-muted)" }}
                >
                  {t(lang, "album.emptyDesc")}
                </p>
              </div>
            ) : (
              <div className="grid grid-cols-2 sm:grid-cols-3 gap-3">
                {filtered.map((shot, idx) => (
                  <ShotThumb
                    key={shot.path}
                    shot={shot}
                    onClick={() => {
                      sounds.confirm();
                      setViewerIdx(idx);
                    }}
                  />
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
