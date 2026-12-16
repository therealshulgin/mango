import React, { useEffect, useState } from "react";
import {
  Check,
  Copy,
  Flag,
  FolderOpen,
  Hammer,
  HardDrive,
  Layers,
  Loader2,
  Package,
  Plus,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { api, formatBytes, formatPlaytime } from "../../lib/api";
import { sanitizeCollectionColor } from "../../lib/collections";
import { formatBackendError, t, type Lang, type TranslationKey } from "../../lib/i18n";
import { COMPLETION_STATUSES, STATUS_COLORS, normalizeCompletionStatus } from "../../lib/libraryStatus";
import { EMULATION_ENGINES, type Platform } from "../../lib/platforms";
import { sounds } from "../../lib/sounds";
import type {
  CompletionStatus,
  DumpVerifyResult,
  GameCollection,
  GameEntry,
  GameStorageInfo,
  SwitchAddonState,
  UpdateInfo,
} from "../../types/mango";
import { type DrawerTab } from "./DrawerTabs";
import { MissingFilesCard } from "./MissingFilesCard";
import { QuickActions } from "./QuickActions";
import { UpdateCard } from "./UpdateCard";

interface OverviewTabProps {
  game: GameEntry;
  lang: Lang;
  running?: boolean;
  updateInfo?: UpdateInfo;
  updating: boolean;
  /** For an emulated game: its recomp in the catalog, when there is one. */
  recompName?: string;
  onOpenRecomp?: () => void;
  /** For an emulated game: what the player's controller does in it, a line each. */
  playHints: string[];
  onReinstall: () => void;
  onOpenPrepare: () => void;
  onRunUpdate: () => void;
  onOpenArtwork: () => void;
  onCreateShortcut: () => void;
  onAddToSteam?: () => void;
  collections?: GameCollection[];
  onToggleCollection?: (collectionId: string) => void;
  onManageCollections?: () => void;
  onSetCompletionStatus?: (status: CompletionStatus | null) => void;
  onToast: (msg: string) => void;
  setTab: React.Dispatch<React.SetStateAction<DrawerTab>>;
}

const STATUS_LABELS: Record<CompletionStatus, TranslationKey> = {
  backlog: "status.backlog",
  playing: "status.playing",
  completed: "status.completed",
  mastered: "status.mastered",
};

function formatAdapterLabel({ adapter, platform }: GameEntry, lang: Lang): string {
  switch (adapter) {
    case "totk_recomp":
      return "TotK Recomp";
    case "dkb_recomp":
      return "DKB Recomp";
    case "longshot":
      return "Longshot";
    case "mkw_recomp":
      return "MKW Recomp";
    case "odyssey_recomp":
      return "Odyssey Recomp";
    case "las_recomp":
      return "LAS Recomp";
    case "recomp_manifest":
      return "Recomp Manifest";
    case "manual":
      return t(lang, "drawer.adapterManual");
    case "emulated":
      return `${t(lang, "tile.emulation")} · ${EMULATION_ENGINES[platform as Platform] ?? platform}`;
    default:
      return String(adapter).replace(/_/g, " ");
  }
}

function baseNameOf(p: string): string {
  const parts = p.replace(/\\/g, "/").split("/");
  return parts[parts.length - 1] || p;
}

function parentDirOf(p: string): string {
  const normalized = p.replace(/\\/g, "/");
  const idx = normalized.lastIndexOf("/");
  if (idx <= 0) return p;
  const dir = p.slice(0, idx);
  return dir.endsWith(":") ? `${dir}\\` : dir;
}

/**
 * The game sheet's first tab: the recomp of an emulated game, the files to repair or the
 * preparation to run, playtime and adapter, the update status and the quick actions.
 */
export const OverviewTab: React.FC<OverviewTabProps> = ({
  game,
  lang,
  running = false,
  updateInfo,
  updating,
  recompName,
  onOpenRecomp,
  playHints,
  onReinstall,
  onOpenPrepare,
  onRunUpdate,
  onOpenArtwork,
  onCreateShortcut,
  onAddToSteam,
  collections = [],
  onToggleCollection,
  onManageCollections,
  onSetCompletionStatus,
  onToast,
  setTab,
}) => {
  const currentStatus = normalizeCompletionStatus(game.completion_status);
  const [storage, setStorage] = useState<GameStorageInfo | null>(null);
  const [clearingCache, setClearingCache] = useState(false);
  const [addonState, setAddonState] = useState<SwitchAddonState | null>(null);
  const [addonBusy, setAddonBusy] = useState<"Update" | "DLC" | null>(null);
  const [verifyingDump, setVerifyingDump] = useState(false);
  const [verifyResult, setVerifyResult] = useState<DumpVerifyResult | null>(null);

  const isSwitchEmulated =
    game.adapter === "emulated" &&
    (game.platform === "Switch" || game.platform === "Switch 2") &&
    Boolean(game.rom?.game_code);
  const hasSwitchUpdates = (game.rom?.updates?.length ?? 0) > 0;
  const hasSwitchDlcs = (game.rom?.dlcs?.length ?? 0) > 0;

  useEffect(() => {
    let cancelled = false;
    setStorage(null);
    setVerifyResult(null);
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

  useEffect(() => {
    if (!isSwitchEmulated || (!hasSwitchUpdates && !hasSwitchDlcs)) {
      setAddonState(null);
      return;
    }
    let cancelled = false;
    api
      .getSwitchAddonState(game.id)
      .then((st) => {
        if (!cancelled) setAddonState(st);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [game.id, isSwitchEmulated, hasSwitchUpdates, hasSwitchDlcs]);

  const handleToggleSwitchAddon = async (addon: "Update" | "DLC", nextEnabled: boolean) => {
    if (running) {
      onToast(formatBackendError(lang, "GAME_RUNNING"));
      return;
    }
    sounds.tick();
    setAddonBusy(addon);
    try {
      const updated = await api.setSwitchAddonEnabled(game.id, addon, nextEnabled);
      setAddonState(updated);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setAddonBusy(null);
    }
  };

  const handleCopyText = async (text: string, toastMsg: string) => {
    try {
      await navigator.clipboard.writeText(text);
      sounds.confirm();
      onToast(toastMsg);
    } catch {
      onToast(text);
    }
  };

  const handleVerifyDump = async () => {
    sounds.tick();
    setVerifyingDump(true);
    try {
      const res = await api.verifyGameDump(game.id);
      setVerifyResult(res);
      if (!res.ok) {
        onToast(t(lang, "ctx.dumpInvalid", { name: game.name }));
      }
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setVerifyingDump(false);
    }
  };

  const handleClearShaderCache = async () => {
    sounds.tick();
    setClearingCache(true);
    try {
      const freed = await api.clearGameShaderCache(game.id);
      onToast(
        t(lang, "drawer.shaderCacheCleared", {
          size: formatBytes(freed, lang),
        })
      );
      const refreshed = await api.getGameStorageInfo(game.id);
      setStorage(refreshed);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setClearingCache(false);
    }
  };

  return (
  <>
    {recompName && onOpenRecomp && (
      <button
        type="button"
        onClick={onOpenRecomp}
        className="w-full rounded-2xl p-4 flex items-center justify-between gap-3 text-left cursor-pointer hover:brightness-110 transition-all"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <span className="min-w-0">
          <span
            className="block text-[11px] font-semibold"
            style={{ color: "var(--text-muted)" }}
          >
            {t(lang, "drawer.recompAvailable")}
          </span>
          <span className="block text-sm font-bold truncate">{recompName}</span>
        </span>
        <span className="text-xs font-bold shrink-0 text-[var(--accent-text)]">
          {t(lang, "drawer.seeInCatalog")}
        </span>
      </button>
    )}

    {playHints.length > 0 && (
      <div className="text-xs font-semibold px-1 space-y-0.5" style={{ color: "var(--text-muted)" }}>
        {playHints.map((hint) => (
          <p key={hint}>{hint}</p>
        ))}
      </div>
    )}

    {game.missing_files && (
      <MissingFilesCard
        game={game}
        lang={lang}
        busy={updating}
        onReinstall={onReinstall}
      />
    )}

    {/* Prepare Wizard prompt when initial setup hasn't been completed yet */}
    {game.needs_prepare && game.prepare_program && !game.missing_files && (
      <div
        className="rounded-2xl p-4 space-y-2.5"
        style={{
          background: "rgba(245, 158, 11, 0.12)",
          border: "1px solid rgba(245, 158, 11, 0.35)",
        }}
      >
        <div className="flex items-center gap-2 text-xs font-extrabold text-[var(--warning)]">
          <Hammer className="w-4 h-4 shrink-0" />
          <span>{t(lang, game.prepared_version ? "drawer.prepareAgainTitle" : "drawer.needsPrepareTitle")}</span>
        </div>
        <p
          className="text-xs leading-relaxed"
          style={{ color: "var(--text-secondary)" }}
        >
          {game.prepare_label ||
            t(lang, game.prepared_version ? "drawer.prepareAgainDesc" : "drawer.needsPrepareDesc")}
        </p>
        <button
          onClick={onOpenPrepare}
          className="w-full py-2 rounded-xl text-xs font-bold text-white cursor-pointer hover:brightness-110"
          style={{
            background: "var(--warning-gradient)",
          }}
        >
          {t(lang, "drawer.openPrepareWizard")}
        </button>
      </div>
    )}

    {/* Stats cards */}
    <div className="grid grid-cols-2 gap-3">
      <div
        className="rounded-2xl p-3.5"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div
          className="text-[11px] font-semibold"
          style={{ color: "var(--text-muted)" }}
        >
          {t(lang, "drawer.playtime")}
        </div>
        <div className="text-lg font-extrabold mt-0.5 tabular-nums">
          {formatPlaytime(game.playtime_seconds, lang)}
        </div>
      </div>
      <div
        className="rounded-2xl p-3.5"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div
          className="text-[11px] font-semibold"
          style={{ color: "var(--text-muted)" }}
        >
          {t(lang, "drawer.adapter")}
        </div>
        <div className="text-sm font-bold mt-1 truncate">
          {formatAdapterLabel(game, lang)}
        </div>
      </div>
    </div>

    {/* Grouped Switch content: Base title ID, updates & DLC list */}
    {game.rom &&
      (game.platform === "Switch" ||
        game.platform === "Switch 2" ||
        (game.rom.updates?.length ?? 0) > 0 ||
        (game.rom.dlcs?.length ?? 0) > 0 ||
        Boolean(game.rom.patch_version)) && (
        <div
          data-drawer-switch-content="true"
          className="rounded-2xl p-3.5 space-y-2.5"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span
              className="text-[11px] font-semibold flex items-center gap-1.5"
              style={{ color: "var(--text-muted)" }}
            >
              <Package className="w-3.5 h-3.5" />
              <span>{t(lang, "drawer.switchContent")}</span>
            </span>
            <div className="flex flex-wrap items-center gap-1.5">
              {game.rom.game_code && (
                <button
                  type="button"
                  data-copy-title-id="true"
                  onClick={() =>
                    void handleCopyText(
                      game.rom!.game_code,
                      t(lang, "ctx.titleIdCopied", { id: game.rom!.game_code })
                    )
                  }
                  title={t(lang, "ctx.copyTitleId")}
                  className="px-2 py-0.5 rounded-full text-[10px] font-mono font-bold flex items-center gap-1 cursor-pointer hover:brightness-110"
                  style={{
                    background: "var(--bg-surface)",
                    border: "1px solid var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  <span>{game.rom.game_code}</span>
                  <Copy className="w-2.5 h-2.5 opacity-70" />
                </button>
              )}
              {game.rom.patch_version && (
                <span
                  className="px-2 py-0.5 rounded-full text-[10px] font-mono font-bold"
                  style={{
                    background: "rgba(34,197,94,0.14)",
                    color: "var(--success)",
                  }}
                >
                  {game.rom.patch_version}
                </span>
              )}
            </div>
          </div>

          <div className="space-y-1.5 text-[11px]">
            <div
              className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl"
              style={{ background: "var(--bg-surface)" }}
            >
              <div className="min-w-0 flex items-center gap-2">
                <span
                  className="px-1.5 py-0.5 rounded text-[9px] font-extrabold uppercase shrink-0"
                  style={{ background: "rgba(59,130,246,0.16)", color: "var(--info)" }}
                >
                  {t(lang, "drawer.switchBase")}
                </span>
                <span className="truncate font-semibold" title={game.rom.path}>
                  {baseNameOf(game.rom.path)}
                </span>
              </div>
              <button
                type="button"
                onClick={() =>
                  api
                    .openFolder(parentDirOf(game.rom!.path))
                    .catch((e) => onToast(formatBackendError(lang, e)))
                }
                title={t(lang, "home.dockFolder")}
                className="p-1 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer shrink-0"
                style={{ color: "var(--text-muted)" }}
              >
                <FolderOpen className="w-3 h-3" />
              </button>
            </div>

            {(game.rom.updates ?? []).map((updPath) => (
              <div
                key={updPath}
                className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl"
                style={{ background: "var(--bg-surface)" }}
              >
                <div className="min-w-0 flex items-center gap-2">
                  <span
                    className="px-1.5 py-0.5 rounded text-[9px] font-extrabold uppercase shrink-0"
                    style={{ background: "rgba(34,197,94,0.16)", color: "var(--success)" }}
                  >
                    {t(lang, "drawer.switchUpdateTag")}
                  </span>
                  <span className="truncate font-medium" title={updPath}>
                    {baseNameOf(updPath)}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() =>
                    api
                      .openFolder(parentDirOf(updPath))
                      .catch((e) => onToast(formatBackendError(lang, e)))
                  }
                  title={t(lang, "home.dockFolder")}
                  className="p-1 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer shrink-0"
                  style={{ color: "var(--text-muted)" }}
                >
                  <FolderOpen className="w-3 h-3" />
                </button>
              </div>
            ))}

            {(game.rom.dlcs ?? []).map((dlcPath) => (
              <div
                key={dlcPath}
                className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl"
                style={{ background: "var(--bg-surface)" }}
              >
                <div className="min-w-0 flex items-center gap-2">
                  <span
                    className="px-1.5 py-0.5 rounded text-[9px] font-extrabold uppercase shrink-0"
                    style={{ background: "rgba(168,85,247,0.18)", color: "var(--violet)" }}
                  >
                    DLC
                  </span>
                  <span className="truncate font-medium" title={dlcPath}>
                    {baseNameOf(dlcPath)}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() =>
                    api
                      .openFolder(parentDirOf(dlcPath))
                      .catch((e) => onToast(formatBackendError(lang, e)))
                  }
                  title={t(lang, "home.dockFolder")}
                  className="p-1 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer shrink-0"
                  style={{ color: "var(--text-muted)" }}
                >
                  <FolderOpen className="w-3 h-3" />
                </button>
              </div>
            ))}
          </div>

          {addonState && (hasSwitchUpdates || hasSwitchDlcs) && (
            <div
              className="flex flex-wrap items-center gap-2 pt-1.5"
              style={{ borderTop: "1px solid var(--border-subtle)" }}
            >
              {hasSwitchUpdates && (
                <button
                  type="button"
                  role="switch"
                  aria-checked={addonState.update_enabled}
                  data-switch-addon-toggle="Update"
                  disabled={addonBusy !== null || running}
                  onClick={() =>
                    void handleToggleSwitchAddon("Update", !addonState.update_enabled)
                  }
                  className="px-2.5 py-1 rounded-full text-[11px] font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                  style={
                    addonState.update_enabled
                      ? { background: "rgba(34,197,94,0.16)", color: "var(--success)" }
                      : {
                          background: "var(--bg-surface)",
                          color: "var(--text-muted)",
                          border: "1px solid var(--border-subtle)",
                        }
                  }
                >
                  <span>
                    {addonState.update_enabled
                      ? t(lang, "drawer.switchUpdateOn")
                      : t(lang, "drawer.switchUpdateOff")}
                  </span>
                </button>
              )}
              {hasSwitchDlcs && (
                <button
                  type="button"
                  role="switch"
                  aria-checked={addonState.dlc_enabled}
                  data-switch-addon-toggle="DLC"
                  disabled={addonBusy !== null || running}
                  onClick={() =>
                    void handleToggleSwitchAddon("DLC", !addonState.dlc_enabled)
                  }
                  className="px-2.5 py-1 rounded-full text-[11px] font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                  style={
                    addonState.dlc_enabled
                      ? { background: "rgba(168,85,247,0.18)", color: "var(--violet)" }
                      : {
                          background: "var(--bg-surface)",
                          color: "var(--text-muted)",
                          border: "1px solid var(--border-subtle)",
                        }
                  }
                >
                  <span>
                    {addonState.dlc_enabled
                      ? t(lang, "drawer.switchDlcOn")
                      : t(lang, "drawer.switchDlcOff")}
                  </span>
                </button>
              )}
            </div>
          )}
        </div>
      )}

    {/* Update status card */}
    {updateInfo && (
      <UpdateCard
        lang={lang}
        updateInfo={updateInfo}
        updating={updating}
        onRunUpdate={onRunUpdate}
        onToast={onToast}
      />
    )}

    {/* Storage breakdown & shader cache purge */}
    {storage &&
      (storage.game_bytes > 0 ||
        storage.saves_bytes > 0 ||
        storage.mods_bytes > 0 ||
        storage.shader_cache_bytes > 0) && (
        <div
          data-drawer-storage="true"
          className="rounded-2xl p-3.5 space-y-2.5"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex items-center justify-between gap-2">
            <span
              className="text-[11px] font-semibold flex items-center gap-1.5"
              style={{ color: "var(--text-muted)" }}
            >
              <HardDrive className="w-3.5 h-3.5" />
              <span>{t(lang, "drawer.storageTitle")}</span>
            </span>
            <div className="flex items-center gap-1.5">
              {game.adapter === "emulated" && (
                <button
                  type="button"
                  disabled={verifyingDump}
                  data-drawer-verify-dump="true"
                  onClick={() => void handleVerifyDump()}
                  className="px-2.5 py-1 rounded-xl text-[11px] font-bold flex items-center gap-1 cursor-pointer transition-colors disabled:opacity-50"
                  style={{
                    background: "var(--bg-surface)",
                    border: "1px solid var(--border-subtle)",
                    color: "var(--info)",
                  }}
                >
                  {verifyingDump ? (
                    <Loader2 className="w-3 h-3 animate-spin" />
                  ) : (
                    <ShieldCheck className="w-3 h-3" />
                  )}
                  <span>{t(lang, "ctx.verifyDump")}</span>
                </button>
              )}
              {storage.shader_cache_bytes > 0 && (
                <button
                  type="button"
                  disabled={clearingCache}
                  data-clear-shader-cache="true"
                  onClick={handleClearShaderCache}
                  className="px-2.5 py-1 rounded-xl text-[11px] font-bold flex items-center gap-1 cursor-pointer transition-colors disabled:opacity-50"
                  style={{
                    background: "var(--bg-surface)",
                    border: "1px solid var(--border-subtle)",
                    color: "var(--warning)",
                  }}
                >
                  <Trash2 className="w-3 h-3" />
                  <span>{t(lang, "drawer.clearShaderCache")}</span>
                </button>
              )}
            </div>
          </div>
          {verifyResult && (
            <div
              data-dump-verify-result="true"
              className="rounded-xl px-2.5 py-1.5 text-[11px] flex items-center justify-between gap-2"
              style={{
                background: verifyResult.ok
                  ? "rgba(34, 197, 94, 0.12)"
                  : "rgba(239, 68, 68, 0.12)",
                color: verifyResult.ok ? "var(--success)" : "var(--danger)",
              }}
            >
              <span className="font-semibold truncate">
                {verifyResult.ok
                  ? `${verifyResult.format} · ${formatBytes(verifyResult.size_bytes, lang)}`
                  : t(lang, "ctx.dumpInvalid", { name: game.name })}
              </span>
              {verifyResult.sha256 && (
                <button
                  type="button"
                  onClick={() =>
                    void handleCopyText(
                      verifyResult.sha256!,
                      t(lang, "ctx.shaCopied")
                    )
                  }
                  title={verifyResult.sha256}
                  className="font-mono text-[10px] flex items-center gap-1 cursor-pointer shrink-0 hover:underline"
                >
                  <span>{verifyResult.sha256.slice(0, 12)}…</span>
                  <Copy className="w-2.5 h-2.5" />
                </button>
              )}
            </div>
          )}
          <div className="grid grid-cols-2 gap-x-3 gap-y-1 text-[11px]">
            <div className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--text-muted)" }}>{t(lang, "drawer.storageGame")}</span>
              <span className="font-semibold tabular-nums">{formatBytes(storage.game_bytes, lang)}</span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--text-muted)" }}>{t(lang, "drawer.storageSaves")}</span>
              <span className="font-semibold tabular-nums">{formatBytes(storage.saves_bytes, lang)}</span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--text-muted)" }}>{t(lang, "drawer.storageMods")}</span>
              <span className="font-semibold tabular-nums">{formatBytes(storage.mods_bytes, lang)}</span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span style={{ color: "var(--text-muted)" }}>{t(lang, "drawer.storageShaders")}</span>
              <span className="font-semibold tabular-nums">{formatBytes(storage.shader_cache_bytes, lang)}</span>
            </div>
          </div>

          {addonState && (hasSwitchUpdates || hasSwitchDlcs) && (
            <div
              className="flex flex-wrap items-center gap-2 pt-1.5"
              style={{ borderTop: "1px solid var(--border-subtle)" }}
            >
              {hasSwitchUpdates && (
                <button
                  type="button"
                  role="switch"
                  aria-checked={addonState.update_enabled}
                  data-switch-addon-toggle="Update"
                  disabled={addonBusy !== null || running}
                  onClick={() =>
                    void handleToggleSwitchAddon("Update", !addonState.update_enabled)
                  }
                  className="px-2.5 py-1 rounded-full text-[11px] font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                  style={
                    addonState.update_enabled
                      ? { background: "rgba(34,197,94,0.16)", color: "var(--success)" }
                      : {
                          background: "var(--bg-surface)",
                          color: "var(--text-muted)",
                          border: "1px solid var(--border-subtle)",
                        }
                  }
                >
                  <span>
                    {addonState.update_enabled
                      ? t(lang, "drawer.switchUpdateOn")
                      : t(lang, "drawer.switchUpdateOff")}
                  </span>
                </button>
              )}
              {hasSwitchDlcs && (
                <button
                  type="button"
                  role="switch"
                  aria-checked={addonState.dlc_enabled}
                  data-switch-addon-toggle="DLC"
                  disabled={addonBusy !== null || running}
                  onClick={() =>
                    void handleToggleSwitchAddon("DLC", !addonState.dlc_enabled)
                  }
                  className="px-2.5 py-1 rounded-full text-[11px] font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                  style={
                    addonState.dlc_enabled
                      ? { background: "rgba(168,85,247,0.18)", color: "var(--violet)" }
                      : {
                          background: "var(--bg-surface)",
                          color: "var(--text-muted)",
                          border: "1px solid var(--border-subtle)",
                        }
                  }
                >
                  <span>
                    {addonState.dlc_enabled
                      ? t(lang, "drawer.switchDlcOn")
                      : t(lang, "drawer.switchDlcOff")}
                  </span>
                </button>
              )}
            </div>
          )}
        </div>
      )}

    {/* Per-game local completion status */}
    {onSetCompletionStatus && (
      <div
        data-drawer-progress="true"
        className="rounded-2xl p-3.5 space-y-2"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div
          className="text-[11px] font-semibold flex items-center gap-1.5"
          style={{ color: "var(--text-muted)" }}
        >
          <Flag className="w-3.5 h-3.5" />
          <span>{t(lang, "status.title")}</span>
        </div>
        <div className="flex flex-wrap gap-1.5">
          {COMPLETION_STATUSES.map((st) => {
            const active = currentStatus === st;
            const accent = STATUS_COLORS[st];
            return (
              <button
                key={st}
                type="button"
                data-status-choice={st}
                aria-pressed={active}
                onClick={() => {
                  sounds.tick();
                  onSetCompletionStatus(active ? null : st);
                }}
                className="px-2.5 py-1 rounded-full text-[11px] font-bold flex items-center gap-1.5 cursor-pointer transition-all"
                style={
                  active
                    ? {
                        background: `${accent}2b`,
                        border: `1px solid ${accent}`,
                        color: "var(--text-primary)",
                      }
                    : {
                        background: "var(--bg-surface)",
                        border: "1px solid var(--border-subtle)",
                        color: "var(--text-secondary)",
                      }
                }
              >
                <span
                  className="w-2 h-2 rounded-full"
                  style={{ background: accent }}
                />
                <span>{t(lang, STATUS_LABELS[st])}</span>
              </button>
            );
          })}
        </div>
      </div>
    )}

    {/* Switch-style Groups assignment */}
    {onToggleCollection && (
      <div
        className="rounded-2xl p-3.5 space-y-2"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div className="flex items-center justify-between gap-2">
          <span
            className="text-[11px] font-semibold flex items-center gap-1.5"
            style={{ color: "var(--text-muted)" }}
          >
            <Layers className="w-3.5 h-3.5" />
            <span>{t(lang, "col.drawerTitle")}</span>
          </span>
          {onManageCollections && (
            <button
              type="button"
              onClick={() => {
                sounds.confirm();
                onManageCollections();
              }}
              className="text-[11px] font-bold flex items-center gap-1 cursor-pointer text-[var(--accent-text)]"
            >
              <Plus className="w-3 h-3" />
              <span>{t(lang, "col.manage")}</span>
            </button>
          )}
        </div>
        {collections.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {collections.map((col) => {
              const inCol = col.game_ids.includes(game.id);
              const safeColor = sanitizeCollectionColor(col.color);
              return (
                <button
                  key={col.id}
                  type="button"
                  aria-pressed={inCol}
                  onClick={() => {
                    sounds.tick();
                    onToggleCollection(col.id);
                  }}
                  className="px-2.5 py-1 rounded-full text-[11px] font-bold flex items-center gap-1.5 cursor-pointer transition-all"
                  style={
                    inCol
                      ? {
                          background: `${safeColor}2b`,
                          border: `1px solid ${safeColor}`,
                          color: "var(--text-primary)",
                        }
                      : {
                          background: "var(--bg-surface)",
                          border: "1px solid var(--border-subtle)",
                          color: "var(--text-secondary)",
                        }
                  }
                >
                  <span
                    className="w-2 h-2 rounded-full"
                    style={{ background: safeColor }}
                  />
                  <span>{col.name}</span>
                  {inCol && <Check className="w-3 h-3" />}
                </button>
              );
            })}
          </div>
        )}
      </div>
    )}

    {/* Quick Actions */}
    <QuickActions
      game={game}
      lang={lang}
      onOpenArtwork={onOpenArtwork}
      onCreateShortcut={onCreateShortcut}
      onAddToSteam={onAddToSteam}
      onToast={onToast}
      setTab={setTab}
    />
  </>
  );
};
