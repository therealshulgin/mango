import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  Check,
  ChevronRight,
  Copy,
  Disc,
  FolderOpen,
  Gamepad2,
  Hammer,
  Info,
  Layers,
  MonitorUp,
  Play,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  Star,
  Trash2,
  Wrench,
} from "lucide-react";
import { useConfirm } from "../hooks/useConfirm";
import { api, formatBytes } from "../lib/api";
import { sanitizeCollectionColor } from "../lib/collections";
import { useDialog } from "../lib/dialog";
import { formatBackendError, t, type Lang, type TranslationKey } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import { LINUX } from "../lib/system";
import type {
  GameCollection,
  GameEntry,
  GameStorageInfo,
  LaunchSessionOptions,
} from "../types/mango";
import type { DrawerTab } from "./drawer/DrawerTabs";

interface GameContextMenuProps {
  game: GameEntry;
  x: number;
  y: number;
  lang: Lang;
  running: boolean;
  canOpenProjectScreen: boolean;
  switchDockedDefault: boolean;
  mangohudEnabled: boolean;
  collections: GameCollection[];
  onClose: () => void;
  onLaunch: (session?: LaunchSessionOptions) => void;
  onStop: () => void;
  onOpenDetails: (tab?: DrawerTab) => void;
  onToggleFavorite: () => void;
  onCreateShortcut: () => void;
  onAddToSteam: () => void;
  onToggleCollection: (collectionId: string) => void;
  onRemove: () => void;
  onToast: (msg: string) => void;
}

type SubmenuId = "playWith" | "folders" | "addTo" | "data" | null;

function parentDirOf(p: string): string {
  const norm = p.replace(/\\/g, "/");
  const idx = norm.lastIndexOf("/");
  if (idx <= 0) return p;
  const dir = p.slice(0, idx);
  return dir.endsWith(":") ? `${dir}\\` : dir;
}

function dumpFailureKey(detail?: string): TranslationKey {
  switch (detail) {
    case "missing":
      return "ctx.dumpMissing";
    case "empty":
      return "ctx.dumpEmpty";
    case "read_failed":
      return "ctx.dumpReadFailed";
    default:
      return "ctx.dumpInvalid";
  }
}

/** Compact PC right-click context menu exposing frequent actions in 1 click while keeping the drawer for gamepad/full management. */
export const GameContextMenu: React.FC<GameContextMenuProps> = ({
  game,
  x,
  y,
  lang,
  running,
  canOpenProjectScreen,
  switchDockedDefault,
  mangohudEnabled,
  collections,
  onClose,
  onLaunch,
  onStop,
  onOpenDetails,
  onToggleFavorite,
  onCreateShortcut,
  onAddToSteam,
  onToggleCollection,
  onRemove,
  onToast,
}) => {
  const menuRef = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState({ left: x, top: y });
  const [submenu, setSubmenu] = useState<SubmenuId>(null);
  const [storage, setStorage] = useState<GameStorageInfo | null>(null);
  const { armed: removeArmed, press: pressRemove } = useConfirm();
  const confirmRemove = removeArmed === "remove";

  useDialog(menuRef, {
    onBack: () => {
      sounds.back();
      onClose();
      return true;
    },
  });

  const emulated = game.adapter === "emulated";
  const isSwitch = emulated && (game.platform === "Switch" || game.platform === "Switch 2");
  const isCemuPacks = emulated && game.platform === "Wii U" && Boolean(game.rom?.game_code);
  const hasModsOrPacks = Boolean(game.mods_dir) || isCemuPacks;
  const extraDiscs = emulated ? game.rom?.discs ?? [] : [];
  const titleId = game.rom?.game_code?.trim() || "";

  // A game still to build offers its setup, as its sheet does: Play opens the wizard for it
  const toPrepare = !running && game.needs_prepare && Boolean(game.prepare_program);
  const hasPlayWith =
    !toPrepare && (canOpenProjectScreen || isSwitch || extraDiscs.length > 0 || LINUX);

  // Probe shader cache paths asynchronously so "Open shader cache" / "Clear shader cache" appear when present
  useEffect(() => {
    let cancelled = false;
    api
      .getGameStorageInfo(game.id)
      .then((info) => {
        if (!cancelled) setStorage(info);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [game.id]);

  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const pad = 12;
    const left = Math.max(pad, Math.min(x, window.innerWidth - rect.width - pad));
    const top = Math.max(pad, Math.min(y, window.innerHeight - rect.height - pad));
    setPos({ left, top });
  }, [x, y, submenu, storage, confirmRemove, collections.length]);

  useEffect(() => {
    const onPointerDown = (e: PointerEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onExternalScroll = (e: Event) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        sounds.back();
        onClose();
        return;
      }
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        const el = menuRef.current;
        if (!el) return;
        const items = Array.from(
          el.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]:not([disabled])')
        );
        if (items.length === 0) return;
        e.preventDefault();
        e.stopPropagation();
        const cur = items.indexOf(document.activeElement as HTMLButtonElement);
        const down = e.key === "ArrowDown";
        // From the menu itself, just opened: its first entry, or its last one
        const next =
          cur < 0
            ? items[down ? 0 : items.length - 1]
            : items[(cur + (down ? 1 : -1) + items.length) % items.length];
        next.focus();
      }
    };
    const onResize = () => onClose();
    // The player's wheel closes it, a scroll alone does not: on a game cut by the edge of the window,
    // the page bringing it into view closed the menu as it opened (a scroll bar is pressed first)
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("wheel", onExternalScroll, true);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("wheel", onExternalScroll, true);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("resize", onResize);
    };
  }, [onClose]);

  const shaderCacheDir = (() => {
    const first = storage?.shader_cache_paths?.[0];
    if (!first) return null;
    // Open directory directly if no file extension, else its parent directory
    const base = first.replace(/\\/g, "/").split("/").pop() ?? "";
    return base.includes(".") ? parentDirOf(first) : first;
  })();

  const openDir = (dir: string) => {
    sounds.tick();
    onClose();
    api.openFolder(dir).catch((e) => onToast(formatBackendError(lang, e)));
  };

  const handleCopyTitleId = async () => {
    if (!titleId) return;
    try {
      await navigator.clipboard.writeText(titleId);
      sounds.confirm();
      onToast(t(lang, "ctx.titleIdCopied", { id: titleId }));
    } catch {
      onToast(titleId);
    }
    onClose();
  };

  const handleClearShaderCache = async () => {
    sounds.tick();
    onClose();
    try {
      const freed = await api.clearGameShaderCache(game.id);
      onToast(t(lang, "drawer.shaderCacheCleared", { size: formatBytes(freed, lang) }));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    }
  };

  const handleVerifyDump = async () => {
    sounds.tick();
    onClose();
    onToast(t(lang, "ctx.verifyingDump", { name: game.name }));
    try {
      const res = await api.verifyGameDump(game.id);
      if (res.ok) {
        const shortHash = res.sha256 ? ` · SHA-256 ${res.sha256.slice(0, 12)}…` : "";
        onToast(
          t(lang, "ctx.dumpValid", {
            format: res.format,
            size: formatBytes(res.size_bytes, lang),
            hash: shortHash,
          })
        );
      } else {
        onToast(t(lang, dumpFailureKey(res.detail), { name: game.name }));
      }
    } catch (e) {
      onToast(formatBackendError(lang, e));
    }
  };

  const rowClass =
    "w-full px-3 py-2 rounded-xl text-xs font-semibold flex items-center justify-between gap-3 text-left cursor-pointer hover:bg-[var(--hover-bg)] transition-colors";
  const subRowClass =
    "w-full px-3 py-1.5 rounded-lg text-[11px] font-semibold flex items-center justify-between gap-2 text-left cursor-pointer hover:bg-[var(--hover-bg)] transition-colors";

  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label={game.name}
      data-game-context-menu="true"
      tabIndex={-1}
      className="fixed z-50 w-[264px] max-h-[calc(100vh-24px)] overflow-y-auto mango-scroll rounded-2xl p-1.5 shadow-2xl animate-fade-up select-none outline-none"
      style={{
        left: pos.left,
        top: pos.top,
        background: "var(--bg-surface)",
        border: "1px solid var(--border-strong)",
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {/* Game header strip */}
      <div
        className="px-3 py-1.5 mb-1 flex items-center justify-between gap-2"
        style={{ borderBottom: "1px solid var(--border-subtle)" }}
      >
        <span className="text-[11px] font-extrabold truncate">{game.name}</span>
        <span
          className="text-[10px] font-bold uppercase shrink-0"
          style={{ color: "var(--text-muted)" }}
        >
          {game.platform}
        </span>
      </div>

      {/* Primary Play / Setup / Stop */}
      <button
        type="button"
        role="menuitem"
        data-ctx-action={toPrepare ? "prepare" : "play"}
        onClick={() => {
          onClose();
          if (running) onStop();
          else onLaunch();
        }}
        className={rowClass}
      >
        <span className="flex items-center gap-2.5">
          {running ? (
            <Square className="w-3.5 h-3.5 text-[var(--danger)] fill-current" />
          ) : toPrepare ? (
            <Hammer className="w-3.5 h-3.5 text-[var(--warning)]" />
          ) : (
            <Play className="w-3.5 h-3.5 text-[var(--accent-text)] fill-current" />
          )}
          <span className="font-bold">
            {running
              ? t(lang, "drawer.stopGame")
              : t(lang, toPrepare ? "drawer.prepare" : "drawer.launch")}
          </span>
        </span>
        <span className="text-[10px] font-mono" style={{ color: "var(--text-muted)" }}>
          Enter
        </span>
      </button>

      {/* Play with custom setup */}
      {hasPlayWith && !running && (
        <div>
          <button
            type="button"
            role="menuitem"
            data-ctx-submenu="playWith"
            aria-expanded={submenu === "playWith"}
            onClick={() => {
              sounds.tick();
              setSubmenu((prev) => (prev === "playWith" ? null : "playWith"));
            }}
            className={rowClass}
          >
            <span className="flex items-center gap-2.5">
              <SlidersHorizontal className="w-3.5 h-3.5 text-[var(--info)]" />
              <span>{t(lang, "ctx.playWith")}</span>
            </span>
            <ChevronRight
              className={`w-3.5 h-3.5 transition-transform ${
                submenu === "playWith" ? "rotate-90" : ""
              }`}
              style={{ color: "var(--text-muted)" }}
            />
          </button>
          {submenu === "playWith" && (
            <div
              className="mx-1.5 mb-1 p-1 rounded-xl space-y-0.5"
              style={{ background: "var(--bg-canvas)" }}
            >
              {canOpenProjectScreen && (
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    onClose();
                    onLaunch({ project_screen: true });
                  }}
                  className={subRowClass}
                >
                  <span>{t(lang, "ctx.playProjectScreen")}</span>
                </button>
              )}
              {isSwitch && (
                <>
                  <button
                    type="button"
                    role="menuitem"
                    data-ctx-play-switch-mode="true"
                    onClick={() => {
                      onClose();
                      onLaunch({ switch_docked: !switchDockedDefault });
                    }}
                    className={subRowClass}
                  >
                    <span>
                      {switchDockedDefault
                        ? t(lang, "ctx.playHandheld")
                        : t(lang, "ctx.playDocked")}
                    </span>
                  </button>
                  {titleId && (
                    <button
                      type="button"
                      role="menuitem"
                      data-ctx-play-no-mods="true"
                      onClick={() => {
                        onClose();
                        onLaunch({ disable_mods: true });
                      }}
                      className={subRowClass}
                    >
                      <span>{t(lang, "ctx.playNoMods")}</span>
                    </button>
                  )}
                </>
              )}
              {extraDiscs.map((_, i) => (
                <button
                  key={i}
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    onClose();
                    onLaunch({ disc_index: i + 1 });
                  }}
                  className={subRowClass}
                >
                  <span className="flex items-center gap-1.5">
                    <Disc className="w-3 h-3" />
                    <span>{t(lang, "ctx.playDisc", { num: i + 2 })}</span>
                  </span>
                </button>
              ))}
              {LINUX && (
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    onClose();
                    onLaunch({ mangohud: !mangohudEnabled });
                  }}
                  className={subRowClass}
                >
                  <span>
                    {mangohudEnabled
                      ? t(lang, "ctx.playWithoutMangoHud")
                      : t(lang, "ctx.playWithMangoHud")}
                  </span>
                </button>
              )}
            </div>
          )}
        </div>
      )}

      <div className="my-1" style={{ borderTop: "1px solid var(--border-subtle)" }} />

      {/* Details / Settings / Mods */}
      <button
        type="button"
        role="menuitem"
        data-ctx-action="details"
        onClick={() => {
          onClose();
          onOpenDetails("overview");
        }}
        className={rowClass}
      >
        <span className="flex items-center gap-2.5">
          <Info className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
          <span>{t(lang, "ctx.details")}</span>
        </span>
        <span className="text-[10px] font-mono" style={{ color: "var(--text-muted)" }}>
          X
        </span>
      </button>

      <button
        type="button"
        role="menuitem"
        data-ctx-action="settings"
        onClick={() => {
          onClose();
          onOpenDetails("ini");
        }}
        className={rowClass}
      >
        <span className="flex items-center gap-2.5">
          <SlidersHorizontal className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
          <span>{t(lang, "ctx.gameSettings")}</span>
        </span>
        <span className="text-[10px] font-mono" style={{ color: "var(--text-muted)" }}>
          Ctrl+E
        </span>
      </button>

      {hasModsOrPacks && (
        <button
          type="button"
          role="menuitem"
          data-ctx-action="mods"
          onClick={() => {
            onClose();
            onOpenDetails("mods");
          }}
          className={rowClass}
        >
          <span className="flex items-center gap-2.5">
            <Wrench className="w-3.5 h-3.5 text-[var(--violet)]" />
            <span>
              {t(lang, isCemuPacks ? "drawer.tabGraphicPacks" : "drawer.tabMods")}
            </span>
          </span>
        </button>
      )}

      {/* Open folder submenu */}
      <div>
        <button
          type="button"
          role="menuitem"
          data-ctx-submenu="folders"
          aria-expanded={submenu === "folders"}
          onClick={() => {
            sounds.tick();
            setSubmenu((prev) => (prev === "folders" ? null : "folders"));
          }}
          className={rowClass}
        >
          <span className="flex items-center gap-2.5">
            <FolderOpen className="w-3.5 h-3.5 text-[var(--warning)]" />
            <span>{t(lang, "ctx.openFolder")}</span>
          </span>
          <ChevronRight
            className={`w-3.5 h-3.5 transition-transform ${
              submenu === "folders" ? "rotate-90" : ""
            }`}
            style={{ color: "var(--text-muted)" }}
          />
        </button>
        {submenu === "folders" && (
          <div
            className="mx-1.5 mb-1 p-1 rounded-xl space-y-0.5"
            style={{ background: "var(--bg-canvas)" }}
          >
            <button
              type="button"
              role="menuitem"
              onClick={() => openDir(game.install_dir)}
              className={subRowClass}
            >
              <span>{t(lang, "drawer.storageGame")}</span>
            </button>
            {game.saves_dir && (
              <button
                type="button"
                role="menuitem"
                onClick={() => openDir(game.saves_dir!)}
                className={subRowClass}
              >
                <span>{t(lang, "drawer.storageSaves")}</span>
              </button>
            )}
            {game.mods_dir && (
              <button
                type="button"
                role="menuitem"
                onClick={() => openDir(game.mods_dir!)}
                className={subRowClass}
              >
                <span>{t(lang, "drawer.storageMods")}</span>
              </button>
            )}
            {shaderCacheDir && (
              <button
                type="button"
                role="menuitem"
                onClick={() => openDir(shaderCacheDir)}
                className={subRowClass}
              >
                <span>{t(lang, "drawer.storageShaders")}</span>
              </button>
            )}
          </div>
        )}
      </div>

      {/* Add to... (Desktop, Steam, Groups) */}
      <div>
        <button
          type="button"
          role="menuitem"
          data-ctx-submenu="addTo"
          aria-expanded={submenu === "addTo"}
          onClick={() => {
            sounds.tick();
            setSubmenu((prev) => (prev === "addTo" ? null : "addTo"));
          }}
          className={rowClass}
        >
          <span className="flex items-center gap-2.5">
            <MonitorUp className="w-3.5 h-3.5 text-[var(--info)]" />
            <span>{t(lang, "ctx.addTo")}</span>
          </span>
          <ChevronRight
            className={`w-3.5 h-3.5 transition-transform ${
              submenu === "addTo" ? "rotate-90" : ""
            }`}
            style={{ color: "var(--text-muted)" }}
          />
        </button>
        {submenu === "addTo" && (
          <div
            className="mx-1.5 mb-1 p-1 rounded-xl space-y-0.5"
            style={{ background: "var(--bg-canvas)" }}
          >
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                onClose();
                onCreateShortcut();
              }}
              className={subRowClass}
            >
              <span className="flex items-center gap-1.5">
                <MonitorUp className="w-3 h-3" />
                <span>{t(lang, "drawer.shortcut")}</span>
              </span>
            </button>
            <button
              type="button"
              role="menuitem"
              data-ctx-add-steam="true"
              onClick={() => {
                onClose();
                onAddToSteam();
              }}
              className={subRowClass}
            >
              <span className="flex items-center gap-1.5">
                <Gamepad2 className="w-3 h-3" />
                <span>{t(lang, "ctx.addToSteam")}</span>
              </span>
            </button>
            {collections.length > 0 && (
              <div
                className="pt-1 mt-1 space-y-0.5 max-h-44 overflow-y-auto mango-scroll"
                style={{ borderTop: "1px solid var(--border-subtle)" }}
              >
                {collections.map((col) => {
                  const inCol = col.game_ids.includes(game.id);
                  return (
                    <button
                      key={col.id}
                      type="button"
                      role="menuitem"
                      onClick={() => {
                        sounds.tick();
                        onToggleCollection(col.id);
                      }}
                      className={subRowClass}
                    >
                      <span className="flex items-center gap-1.5 min-w-0">
                        <span
                          className="w-2 h-2 rounded-full shrink-0"
                          style={{ background: sanitizeCollectionColor(col.color) }}
                        />
                        <span className="truncate">{col.name}</span>
                      </span>
                      {inCol && <Check className="w-3 h-3 text-[var(--success)] shrink-0" />}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}
      </div>

      <div className="my-1" style={{ borderTop: "1px solid var(--border-subtle)" }} />

      {/* Favorite & Copy Title ID */}
      <button
        type="button"
        role="menuitem"
        data-ctx-action="favorite"
        onClick={() => {
          onClose();
          onToggleFavorite();
        }}
        className={rowClass}
      >
        <span className="flex items-center gap-2.5">
          <Star
            className="w-3.5 h-3.5"
            style={{ color: game.favorite ? "#FBBF24" : "var(--text-secondary)" }}
            fill={game.favorite ? "#FBBF24" : "none"}
          />
          <span>
            {game.favorite ? t(lang, "ctx.unfavorite") : t(lang, "ctx.favorite")}
          </span>
        </span>
        <span className="text-[10px] font-mono" style={{ color: "var(--text-muted)" }}>
          F
        </span>
      </button>

      {titleId && (
        <button
          type="button"
          role="menuitem"
          data-ctx-copy-title-id="true"
          onClick={() => void handleCopyTitleId()}
          className={rowClass}
        >
          <span className="flex items-center gap-2.5 min-w-0">
            <Copy className="w-3.5 h-3.5 text-[var(--text-secondary)] shrink-0" />
            <span className="truncate">{t(lang, "ctx.copyTitleId")}</span>
          </span>
          <span
            className="text-[10px] font-mono truncate max-w-[78px]"
            style={{ color: "var(--text-muted)" }}
          >
            {titleId}
          </span>
        </button>
      )}

      {/* Data & maintenance */}
      <div>
        <button
          type="button"
          role="menuitem"
          data-ctx-submenu="data"
          aria-expanded={submenu === "data"}
          onClick={() => {
            sounds.tick();
            setSubmenu((prev) => (prev === "data" ? null : "data"));
          }}
          className={rowClass}
        >
          <span className="flex items-center gap-2.5">
            <Layers className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
            <span>{t(lang, "ctx.dataMenu")}</span>
          </span>
          <ChevronRight
            className={`w-3.5 h-3.5 transition-transform ${
              submenu === "data" ? "rotate-90" : ""
            }`}
            style={{ color: "var(--text-muted)" }}
          />
        </button>
        {submenu === "data" && (
          <div
            className="mx-1.5 mb-1 p-1 rounded-xl space-y-0.5"
            style={{ background: "var(--bg-canvas)" }}
          >
            {emulated && (
              <button
                type="button"
                role="menuitem"
                data-ctx-verify-dump="true"
                onClick={() => void handleVerifyDump()}
                className={subRowClass}
              >
                <span className="flex items-center gap-1.5">
                  <ShieldCheck className="w-3 h-3 text-[var(--success)]" />
                  <span>{t(lang, "ctx.verifyDump")}</span>
                </span>
              </button>
            )}
            {(storage?.shader_cache_bytes ?? 0) > 0 && (
              <button
                type="button"
                role="menuitem"
                onClick={() => void handleClearShaderCache()}
                className={subRowClass}
                style={{ color: "var(--warning)" }}
              >
                <span className="flex items-center gap-1.5">
                  <Trash2 className="w-3 h-3" />
                  <span>
                    {t(lang, "drawer.clearShaderCache")} (
                    {formatBytes(storage!.shader_cache_bytes, lang)})
                  </span>
                </span>
              </button>
            )}
            <button
              type="button"
              role="menuitem"
              onClick={() =>
                pressRemove("remove", () => {
                  onClose();
                  onRemove();
                })
              }
              className={subRowClass}
              style={{ color: "var(--danger)" }}
            >
              <span className="flex items-center gap-1.5">
                <Trash2 className="w-3 h-3" />
                <span>
                  {confirmRemove
                    ? t(lang, "drawer.removeConfirm")
                    : t(lang, "drawer.removeBtn")}
                </span>
              </span>
            </button>
          </div>
        )}
      </div>
    </div>
  );
};
