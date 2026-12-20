import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowUpCircle,
  Bookmark,
  Check,
  FileWarning,
  Hammer,
  HardDrive,
  Play,
  Star,
  Trophy,
} from "lucide-react";
import { api, formatPlaytime } from "../lib/api";
import { t, type Lang } from "../lib/i18n";
import { normalizeCompletionStatus, STATUS_COLORS } from "../lib/libraryStatus";
import type { GameEntry, UpdateInfo } from "../types/mango";
import { CoverArt } from "./CoverArt";

interface GameTileProps {
  game: GameEntry;
  lang: Lang;
  focused: boolean;
  running: boolean;
  updateInfo?: UpdateInfo;
  /** Project name, shown when two installed projects of the same game would look alike. */
  projectLabel?: string;
  size?: "carousel" | "grid";
  onFocus: () => void;
  onLaunch: () => void;
  onOpenDetails: () => void;
  onContextMenu?: (e: React.MouseEvent) => void;
}

export const GameTile: React.FC<GameTileProps> = ({
  game,
  lang,
  focused,
  running,
  updateInfo,
  projectLabel,
  size = "carousel",
  onFocus,
  onLaunch,
  onOpenDetails,
  onContextMenu,
}) => {
  const pointerFocusedRef = useRef(false);
  const wasFocusedOnPressRef = useRef(false);

  // The cover, then the icon should the cover show nothing, emptied or cut short (JAQ-10). Each one as its light
  // thumbnail, as the file itself, then as Mango reads it
  const pictures = [...new Set([game.cover_path, game.icon_path])].filter((path): path is string => Boolean(path));
  const list = pictures.join("\n");
  const listRef = useRef(list);
  listRef.current = list;
  // How far it went: of the pictures the game has now only
  const [reached, setReached] = useState<{ list: string; at: number; data: string | null }>({ list, at: 0, data: null });
  const { at, data } = reached.list === list ? reached : { at: 0, data: null };
  const picture = pictures[at] as string | undefined;
  const readByMango = picture !== undefined && /\.(ico|bmp)$/i.test(picture);
  const imgSources = data ? [data] : !picture || readByMango ? [] : [api.thumbUrl(picture), api.assetUrl(picture)!];

  const readPicture = useCallback(
    (path: string) => {
      const reach = (next: { at: number; data: string | null }) => listRef.current === list && setReached({ list, ...next });
      api.readImageDataUrl(path).then(
        (read) => reach({ at, data: read }),
        () => reach({ at: at + 1, data: null })
      );
    },
    [list, at]
  );

  useEffect(() => {
    if (picture && readByMango && !data) readPicture(picture);
  }, [picture, readByMango, data, readPicture]);

  const handleImageError = () => {
    if (data) setReached({ list, at: at + 1, data: null });
    else if (picture) readPicture(picture);
  };

  const emulated = game.adapter === "emulated";
  const status = normalizeCompletionStatus(game.completion_status);
  const showsStatus = running || game.offline || game.needs_prepare;
  const showsPlaytime = focused && !showsStatus;
  const initials = game.name
    .replace(/^The Legend of Zelda:\s*/i, "")
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() || "")
    .join("");

  const dimClass =
    size === "carousel"
      ? "w-[228px] h-[228px] sm:w-[248px] sm:h-[248px]"
      : "w-full aspect-square";

  return (
    <div
      className={`flex flex-col items-center shrink-0 ${
        size === "carousel" ? "pt-10 pb-4 px-1" : "p-1"
      }`}
    >
      {/* Floating Switch OS title right above focused carousel tile */}
      {size === "carousel" && (
        <div
          className={`h-8 mb-2.5 flex items-center justify-center max-w-[260px] transition-all duration-200 ${
            focused
              ? "opacity-100 translate-y-0"
              : "opacity-0 translate-y-1 pointer-events-none"
          }`}
        >
          <span
            className="text-sm font-bold truncate px-3 py-1 rounded-full"
            style={{
              background: "var(--bg-glass)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-primary)",
            }}
          >
            {projectLabel ? `${game.name} · ${projectLabel}` : game.name}
          </span>
        </div>
      )}

      {/* Square Switch 2 Game Tile */}
      <div
        role="button"
        tabIndex={0}
        data-game-tile="true"
        aria-label={projectLabel ? `${game.name} · ${projectLabel}` : game.name}
        aria-current={focused ? "true" : undefined}
        onPointerDown={() => {
          pointerFocusedRef.current = true;
          wasFocusedOnPressRef.current = focused;
        }}
        onFocus={() => {
          const fromPointer = pointerFocusedRef.current;
          pointerFocusedRef.current = false;
          if (!fromPointer && !focused) {
            onFocus();
          }
        }}
        onClick={(e) => {
          if (e.detail === 0 ? focused : wasFocusedOnPressRef.current) {
            onLaunch();
          } else {
            onFocus();
          }
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          onFocus();
          if (onContextMenu) {
            onContextMenu(e);
          } else {
            onOpenDetails();
          }
        }}
        className={`relative ${dimClass} rounded-[26px] cursor-pointer select-none transition-all duration-200 ${
          focused ? "tile-focused z-10" : "tile-idle"
        } ${game.offline ? "opacity-60 grayscale-[35%]" : ""}`}
        style={{
          background: `linear-gradient(145deg, ${game.accent_color}33 0%, var(--bg-surface) 100%)`,
        }}
      >
        <div className="absolute inset-0 rounded-[inherit] overflow-hidden">
          {imgSources.length > 0 ? (
            <CoverArt sources={imgSources} alt={game.name} onError={handleImageError} />
          ) : (
            <div
              // Its title, at the bottom, makes way for what is shown there
              className={`w-full h-full flex flex-col justify-between px-5 pt-5 relative overflow-hidden transition-[padding] duration-200 ${
                showsStatus || showsPlaytime ? "pb-12" : "pb-5"
              }`}
              style={{
                background: `linear-gradient(145deg, ${game.accent_color} 0%, #141821 100%)`,
              }}
            >
              <div
                className="absolute -right-8 -top-8 w-36 h-36 rounded-full opacity-25 blur-xl"
                style={{ background: "#ffffff" }}
              />
              <div className="flex items-center justify-between">
                <span className="flex items-center gap-1.5">
                  <span className="px-2.5 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider bg-black/30 text-white/95 backdrop-blur-sm">
                    {game.platform}
                  </span>
                  {emulated && (
                    <span className="px-2.5 py-0.5 rounded-full text-[10px] font-bold bg-black/30 text-white/95 backdrop-blur-sm">
                      {t(lang, "tile.emulation")}
                    </span>
                  )}
                </span>
                {game.installed_version && !updateInfo?.has_update && !game.favorite && (
                  <span className="text-[11px] font-semibold text-white/80 tabular-nums">
                    v{game.installed_version.split("+")[0].replace(/^v/i, "")}
                  </span>
                )}
              </div>
              <div className="text-5xl font-black tracking-tighter text-white/25 select-none">
                {initials}
              </div>
              <div className="text-base font-extrabold leading-snug text-white drop-shadow-sm line-clamp-2">
                {game.name}
              </div>
            </div>
          )}

          {/* Top badges overlay when cover image is shown */}
          {imgSources.length > 0 && (
            <>
              <div className="absolute inset-x-0 top-0 h-16 bg-gradient-to-b from-black/55 to-transparent pointer-events-none" />
              <div className="absolute top-3 left-3 flex flex-col items-start gap-1.5">
                <span className="flex items-center gap-1.5">
                  <span className="px-2 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider bg-black/55 text-white backdrop-blur-md">
                    {game.platform}
                  </span>
                  {emulated && (
                    <span className="px-2 py-0.5 rounded-full text-[10px] font-bold bg-black/55 text-white backdrop-blur-md">
                      {t(lang, "tile.emulation")}
                    </span>
                  )}
                </span>
                {projectLabel && (
                  <span className="px-2 py-0.5 rounded-full text-[10px] font-bold bg-black/55 text-white backdrop-blur-md max-w-[160px] truncate">
                    {projectLabel}
                  </span>
                )}
              </div>
            </>
          )}

          {/* Top-right badges: completion status, favorite star & update pill */}
          {(status || game.favorite || updateInfo?.has_update) && (
            <div className="absolute top-3 right-3 flex items-center gap-1.5 pointer-events-none">
              {status && (
                <div
                  data-tile-status={status}
                  className="w-6 h-6 rounded-full flex items-center justify-center shadow-lg backdrop-blur-md"
                  style={{
                    background: "rgba(0, 0, 0, 0.55)",
                    color: STATUS_COLORS[status],
                  }}
                >
                  {status === "mastered" ? (
                    <Trophy className="w-3.5 h-3.5" />
                  ) : status === "completed" ? (
                    <Check className="w-3.5 h-3.5 stroke-[2.8]" />
                  ) : status === "playing" ? (
                    <Play className="w-3 h-3 fill-current" />
                  ) : (
                    <Bookmark className="w-3.5 h-3.5" />
                  )}
                </div>
              )}
              {game.favorite && (
                <div
                  data-tile-favorite="true"
                  className="w-6 h-6 rounded-full flex items-center justify-center shadow-lg backdrop-blur-md"
                  style={{
                    background: "rgba(0, 0, 0, 0.55)",
                    color: "#FBBF24",
                  }}
                >
                  <Star className="w-3.5 h-3.5 fill-current" />
                </div>
              )}
              {updateInfo?.has_update && (
                <div
                  title={t(lang, "tile.updateTooltip", {
                    ver: updateInfo.latest_version,
                  })}
                  className="px-2 py-0.5 rounded-full text-[10px] font-bold text-white flex items-center gap-1 shadow-lg"
                  style={{ background: "var(--danger-solid)" }}
                >
                  <ArrowUpCircle className="w-3 h-3" />
                  <span>{t(lang, "tile.updatePill")}</span>
                </div>
              )}
            </div>
          )}

          {/* Running / Offline / Needs Prepare indicator */}
          {running ? (
            <div className="absolute inset-x-3 bottom-3 px-3 py-1.5 rounded-2xl bg-emerald-700/95 text-white text-xs font-bold flex items-center justify-center gap-1.5 shadow-lg backdrop-blur-md">
              <Play className="w-3.5 h-3.5 fill-current animate-pulse" />
              <span>{t(lang, "tile.running")}</span>
            </div>
          ) : game.offline ? (
            <div className="absolute inset-x-3 bottom-3 px-3 py-1.5 rounded-2xl bg-black/80 text-amber-300 text-[11px] font-bold flex items-center justify-center gap-1.5 shadow-lg backdrop-blur-md">
              {game.missing_files ? (
                <FileWarning className="w-3.5 h-3.5" />
              ) : (
                <HardDrive className="w-3.5 h-3.5" />
              )}
              <span>
                {t(lang, game.missing_files ? "tile.missingFiles" : "tile.offline")}
              </span>
            </div>
          ) : game.needs_prepare ? (
            <div className="absolute inset-x-3 bottom-3 px-3 py-1.5 rounded-2xl bg-amber-400/95 text-slate-950 text-[11px] font-extrabold flex items-center justify-center gap-1.5 shadow-lg backdrop-blur-md">
              <Hammer className="w-3.5 h-3.5" />
              <span>{t(lang, "tile.needsPrepare")}</span>
            </div>
          ) : null}

          {/* Bottom subtle metadata bar when focused and not running */}
          {showsPlaytime && (
            <div className="absolute inset-x-0 bottom-0 pt-8 pb-2.5 px-3.5 bg-gradient-to-t from-black/75 via-black/35 to-transparent flex items-end justify-between">
              <span className="text-[11px] font-semibold text-white/90 tabular-nums">
                {formatPlaytime(game.playtime_seconds, lang)}
              </span>
              {game.installed_version && (
                <span className="text-[10px] font-bold px-2 py-0.5 rounded-full bg-black/55 text-white backdrop-blur-md tabular-nums">
                  {game.installed_version.split("+")[0]}
                </span>
              )}
            </div>
          )}
        </div>
      </div>

      {/* Grid mode always shows compact title below */}
      {size === "grid" && (
        <div className="mt-2.5 w-full px-1 text-center">
          <div className="text-sm font-bold truncate" title={game.name}>
            {game.name}
          </div>
          {projectLabel && (
            <div
              className="text-[11px] font-semibold truncate"
              style={{ color: "var(--text-secondary)" }}
            >
              {projectLabel}
            </div>
          )}
          <div
            className="text-[11px] tabular-nums"
            style={{ color: "var(--text-muted)" }}
          >
            {emulated
              ? t(lang, "tile.emulation")
              : game.installed_version
                ? game.installed_version.split("+")[0]
                : game.platform}{" "}
            · {formatPlaytime(game.playtime_seconds, lang)}
          </div>
        </div>
      )}
    </div>
  );
};
