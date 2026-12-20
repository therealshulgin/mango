import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { FolderOpen, Layers, Loader2, RefreshCw, Search } from "lucide-react";
import { api } from "../lib/api";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import { fold } from "../lib/text";
import type { CemuGraphicPacksResponse, GameEntry } from "../types/mango";

interface GameCemuPacksTabProps {
  game: GameEntry;
  lang: Lang;
  running?: boolean;
  onToast: (msg: string) => void;
}

/** Cemu Graphic Packs manager driven directly by Cemu's `rules.txt` + `settings.xml`. */
export const GameCemuPacksTab: React.FC<GameCemuPacksTabProps> = ({
  game,
  lang,
  running = false,
  onToast,
}) => {
  const [data, setData] = useState<CemuGraphicPacksResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyFile, setBusyFile] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const reqSeqRef = useRef(0);

  const load = useCallback(async () => {
    const seq = ++reqSeqRef.current;
    setLoading(true);
    try {
      const res = await api.listCemuGraphicPacks(game.id);
      if (seq === reqSeqRef.current) setData(res);
    } catch (e) {
      if (seq === reqSeqRef.current) onToast(formatBackendError(lang, e));
    } finally {
      if (seq === reqSeqRef.current) setLoading(false);
    }
  }, [game.id, lang, onToast]);

  useEffect(() => {
    void load();
  }, [load]);

  const filtered = useMemo(() => {
    const packs = data?.packs ?? [];
    const q = fold(query.trim());
    if (!q) return packs;
    return packs.filter(
      (p) =>
        fold(p.name).includes(q) ||
        fold(p.category).includes(q) ||
        fold(p.description).includes(q)
    );
  }, [data, query]);

  const handleToggle = async (filename: string, enabled: boolean) => {
    if (running) {
      onToast(formatBackendError(lang, "GAME_RUNNING"));
      return;
    }
    sounds.tick();
    setBusyFile(filename);
    try {
      const next = await api.setCemuGraphicPackEnabled(game.id, filename, enabled);
      setData(next);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setBusyFile(null);
    }
  };

  if (loading && !data) {
    return (
      <div className="flex items-center justify-center py-12 gap-2 text-xs opacity-70">
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>{t(lang, "cemu.packsLoading")}</span>
      </div>
    );
  }

  return (
    <div className="space-y-4" data-cemu-packs-tab="true">
      <div
        className="rounded-2xl px-3.5 py-2.5 text-[11px] flex items-center justify-between gap-2"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
          color: "var(--text-secondary)",
        }}
      >
        <span>{t(lang, "cemu.packsHint")}</span>
        <div className="flex items-center gap-1 shrink-0">
          {data?.packs_dir && (
            <button
              type="button"
              onClick={() =>
                api
                  .openFolder(data.packs_dir)
                  .catch((e) => onToast(formatBackendError(lang, e)))
              }
              title={t(lang, "mods.openFolder")}
              aria-label={t(lang, "mods.openFolder")}
              className="p-1.5 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5 text-[var(--warning)]" />
            </button>
          )}
          <button
            type="button"
            onClick={() => void load()}
            disabled={loading || busyFile !== null}
            title={t(lang, "diag.refresh")}
            aria-label={t(lang, "diag.refresh")}
            className="p-1.5 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer disabled:opacity-40"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      {(data?.packs.length ?? 0) > 6 && (
        <div className="relative">
          <Search
            className="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
            style={{ color: "var(--text-muted)" }}
          />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t(lang, "cemu.packsFilter")}
            className="w-full pl-8 pr-3 py-2 rounded-xl text-xs outline-none"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-primary)",
            }}
          />
        </div>
      )}

      {filtered.length === 0 ? (
        <div
          className="rounded-2xl p-6 text-center space-y-1.5"
          style={{
            background: "var(--bg-canvas)",
            border: "1px dashed var(--border-strong)",
          }}
        >
          <Layers className="w-7 h-7 mx-auto opacity-40" />
          <div className="text-sm font-bold">{t(lang, "cemu.packsEmptyTitle")}</div>
          <p className="text-xs leading-relaxed" style={{ color: "var(--text-muted)" }}>
            {t(lang, "cemu.packsEmptyDesc")}
          </p>
        </div>
      ) : (
        <div className="space-y-2">
          {filtered.map((pack) => (
            <div
              key={pack.filename}
              data-cemu-pack={pack.filename}
              className="rounded-2xl p-3 flex items-center justify-between gap-3"
              style={{
                background: "var(--bg-canvas)",
                border: pack.enabled
                  ? "1px solid rgba(34, 197, 94, 0.35)"
                  : "1px solid var(--border-subtle)",
                opacity: pack.enabled ? 1 : 0.78,
              }}
            >
              <div className="min-w-0 flex-1 space-y-0.5">
                <div className="text-xs font-bold truncate" title={pack.name}>
                  {pack.name}
                </div>
                {pack.category && (
                  <div
                    className="text-[10px] font-mono truncate"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {pack.category}
                  </div>
                )}
                {pack.description && (
                  <div
                    className="text-[11px] leading-snug line-clamp-2"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {pack.description}
                  </div>
                )}
              </div>

              <button
                type="button"
                role="switch"
                aria-checked={pack.enabled}
                aria-label={t(lang, "mods.toggle", { name: pack.name })}
                disabled={busyFile !== null || running}
                onClick={() => void handleToggle(pack.filename, !pack.enabled)}
                className="w-10 h-6 rounded-full p-0.5 transition-colors cursor-pointer shrink-0 flex items-center disabled:opacity-40"
                style={{
                  background: pack.enabled ? "var(--success-solid)" : "var(--bg-surface)",
                  border: "1px solid var(--border-strong)",
                  justifyContent: pack.enabled ? "flex-end" : "flex-start",
                }}
              >
                <span className="w-4 h-4 rounded-full bg-white shadow-sm block" />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
