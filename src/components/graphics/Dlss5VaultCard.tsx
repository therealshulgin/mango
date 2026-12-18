import React, { useEffect, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronUp,
  ExternalLink,
  FolderInput,
  FolderOpen,
  Loader2,
  Sparkles,
  Trash2,
  Upload,
} from "lucide-react";
import { api } from "../../lib/api";
import { isDeliberateConfirm } from "../../lib/confirm";
import { formatBackendError, t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import type { Dlss5Status } from "../../types/mango";

export type Dlss5BusyAction = "file" | "folder" | "clear" | null;

interface Dlss5VaultCardProps {
  lang: Lang;
  status: Dlss5Status;
  busyAction: Dlss5BusyAction;
  onImportFile: () => void;
  onImportFolder: () => void;
  onClear: () => void;
  onToast: (msg: string) => void;
}

const OFFICIAL_LINKS = [
  { label: "ReShade Add-on", url: "https://reshade.me/#download" },
  { label: "DLSS5-Feeder (GitHub)", url: "https://github.com/jlrouzies-fr/DLSS5-Feeder/releases" },
  { label: "LumeniteFX (GitHub)", url: "https://github.com/umar-afzaal/LumeniteFX" },
] as const;

/** Compact DLSS 5 vault card for Windows Vulkan emulators (Settings → Graphics). */
export const Dlss5VaultCard: React.FC<Dlss5VaultCardProps> = ({
  lang,
  status,
  busyAction,
  onImportFile,
  onImportFolder,
  onClear,
  onToast,
}) => {
  const [guideOpen, setGuideOpen] = useState(false);
  const [confirmClear, setConfirmClear] = useState(false);
  const armedAtRef = useRef(0);
  const timerRef = useRef<number | null>(null);
  const busy = busyAction !== null;

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    };
  }, []);

  // On an RTX 20, 30 or 40, NVIDIA's own neural rendering DLL does nothing: a community one is needed
  const dlssnrFits = status.dlssnr_fits ?? true;
  const ngxReady = status.ngx_dlss.present && status.ngx_dlssnr.present && dlssnrFits;
  const ngxCount = Number(status.ngx_dlss.present) + Number(status.ngx_dlssnr.present);
  // What a game needs: a feeder only beside a Deep Fried Chicken from before 7.0, shaders never
  const feederNeeded = status.feeder_needed ?? true;
  const totalCount = 3 + Number(feederNeeded);
  const missing = status.missing_components;
  const doneCount =
    Number(status.reshade.present && !missing.includes("reshade_old")) +
    Number(status.dfc.present) +
    Number(feederNeeded && status.feeder.present) +
    Number(ngxReady);
  const blocker = missing.includes("gpu")
    ? t(lang, "dlss5.needsRtx")
    : missing.includes("ngx_dlssnr_modified")
      ? t(lang, "dlss5.needsModified")
      : missing.includes("reshade_old")
        ? t(lang, "dlss5.reshadeOld")
        : null;
  const hasVaultFiles =
    typeof status.has_vault_files === "boolean"
      ? status.has_vault_files
      : status.reshade.present ||
        status.dfc.file_count > 0 ||
        status.feeder.present ||
        status.shaders.file_count > 0 ||
        status.ngx_dlssnr.present ||
        status.ngx_dlssd.present;

  const ngxAllNvidiaSigned =
    ngxReady &&
    status.ngx_dlss.nvidia_signed === true &&
    status.ngx_dlssnr.nvidia_signed === true;
  const ngxHasCommunityPatch =
    ngxReady &&
    (status.ngx_dlss.nvidia_signed === false || status.ngx_dlssnr.nvidia_signed === false);

  const ngxDetail = (() => {
    if (status.ngx_dlssnr.present && !dlssnrFits) return t(lang, "dlss5.rtx50Only");
    if (!ngxReady) return `${ngxCount}/2`;
    if (ngxHasCommunityPatch) return t(lang, "dlss5.communityPatch");
    if (ngxAllNvidiaSigned) return t(lang, "dlss5.nvidiaSigned");
    return t(lang, "gfx.rtPresent");
  })();

  const ngxMissingTip = (() => {
    const missing: string[] = [];
    if (!status.ngx_dlss.present) missing.push("nvngx_dlss.dll");
    if (!status.ngx_dlssnr.present) missing.push("nvngx_dlssnr.dll");
    return missing.length > 0 ? missing.join(", ") : "nvngx_dlss.dll, nvngx_dlssnr.dll";
  })();

  const pills = [
    {
      key: "reshade",
      label: t(lang, "dlss5.compReshade"),
      present: status.reshade.present,
      detail: status.reshade.present
        ? status.reshade.version || t(lang, "gfx.rtPresent")
        : t(lang, "gfx.rtMissing"),
      title: "ReShade64.dll (Add-on)",
    },
    {
      key: "dfc",
      label: t(lang, "dlss5.compDfc"),
      present: status.dfc.present,
      detail: status.dfc.present ? status.dfc.version || t(lang, "gfx.rtPresent") : t(lang, "gfx.rtMissing"),
      title: "deep-fried-chicken.addon64, deep-fried-chicken.cfg, deep-fried-chicken-nvngx.dll",
    },
    {
      key: "feeder",
      shown: feederNeeded || status.feeder.present,
      label: t(lang, "dlss5.compFeeder"),
      present: status.feeder.present,
      detail: status.feeder.present
        ? status.feeder.version || t(lang, "gfx.rtPresent")
        : t(lang, "gfx.rtMissing"),
      title: "dlss5-feed.addon64",
    },
    {
      key: "shaders",
      shown: status.shaders.present,
      label: t(lang, "dlss5.compShaders"),
      present: status.shaders.present,
      detail: status.shaders.present
        ? `${status.shaders.file_count}`
        : t(lang, "gfx.rtMissing"),
      title: "reshade-shaders/Shaders (LumeniteFX)",
    },
    {
      key: "ngx",
      label: t(lang, "dlss5.compNgx"),
      present: ngxReady,
      detail: ngxDetail,
      communityPatch: ngxHasCommunityPatch,
      title: ngxMissingTip,
    },
  ];

  const handleClearClick = () => {
    if (!confirmClear) {
      sounds.tick();
      armedAtRef.current = Date.now();
      setConfirmClear(true);
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => {
        setConfirmClear(false);
        timerRef.current = null;
      }, 3500);
      return;
    }
    if (!isDeliberateConfirm(armedAtRef.current)) return;
    setConfirmClear(false);
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    onClear();
  };

  return (
    <section
      data-dlss5-vault="true"
      className="rounded-3xl p-5 space-y-3.5"
      style={{
        background: "var(--bg-surface)",
        border: status.ready
          ? "1px solid rgba(34, 197, 94, 0.3)"
          : "1px solid var(--border-subtle)",
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="space-y-2 min-w-[260px] flex-1">
          <div className="flex items-center gap-2.5">
            <div
              className="w-8 h-8 rounded-2xl flex items-center justify-center shrink-0"
              style={{
                background: status.ready
                  ? "rgba(34, 197, 94, 0.16)"
                  : "rgba(168, 85, 247, 0.16)",
                color: status.ready ? "var(--success)" : "var(--violet)",
              }}
            >
              <Sparkles className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="text-sm font-extrabold">{t(lang, "dlss5.title")}</h2>
                <span
                  className="px-2 py-0.5 rounded-full text-[10px] font-extrabold uppercase tracking-wider"
                  style={
                    status.ready
                      ? {
                          background: "rgba(34, 197, 94, 0.14)",
                          color: "var(--success)",
                          border: "1px solid rgba(34, 197, 94, 0.3)",
                        }
                      : {
                          background: "var(--bg-canvas)",
                          color: "var(--text-secondary)",
                          border: "1px solid var(--border-subtle)",
                        }
                  }
                >
                  {status.ready
                    ? t(lang, "dlss5.ready")
                    : t(lang, "dlss5.progress", { done: doneCount, total: totalCount })}
                </span>
              </div>
              <p className="text-[11px] mt-0.5" style={{ color: "var(--text-muted)" }}>
                {t(lang, "dlss5.desc")}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap gap-1.5 pt-0.5">
            {pills.filter((item) => item.shown !== false).map((item) => (
              <span
                key={item.key}
                title={item.title}
                className="px-2.5 py-1 rounded-full text-[11px] font-mono font-semibold"
                style={
                  item.present
                    ? item.communityPatch
                      ? {
                          background: "rgba(59, 130, 246, 0.14)",
                          color: "var(--info)",
                          border: "1px solid rgba(59, 130, 246, 0.3)",
                        }
                      : {
                          background: "rgba(34, 197, 94, 0.14)",
                          color: "var(--success)",
                          border: "1px solid rgba(34, 197, 94, 0.3)",
                        }
                    : {
                        background: "var(--bg-canvas)",
                        color: "var(--text-muted)",
                        border: "1px solid var(--border-subtle)",
                      }
                }
              >
                {item.label}: {item.detail}
              </span>
            ))}
          </div>
          {blocker && (
            <p className="text-[11px] font-semibold" style={{ color: "var(--warning)" }}>
              {blocker}
            </p>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onImportFile}
            disabled={busy}
            className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-strong)",
              color: "var(--text-primary)",
            }}
          >
            {busyAction === "file" ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--warning)]" />
            ) : (
              <Upload className="w-3.5 h-3.5 text-[var(--warning)]" />
            )}
            <span>{t(lang, "dlss5.importFile")}</span>
          </button>

          <button
            type="button"
            onClick={onImportFolder}
            disabled={busy}
            className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-strong)",
              color: "var(--text-primary)",
            }}
          >
            {busyAction === "folder" ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--accent-text)]" />
            ) : (
              <FolderInput className="w-3.5 h-3.5 text-[var(--accent-text)]" />
            )}
            <span>{t(lang, "dlss5.importFolder")}</span>
          </button>
        </div>
      </div>

      {/* Subtle footer strip: collapsible guide links + vault folder / clear actions */}
      <div
        className="pt-2.5 flex flex-wrap items-center justify-between gap-2"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <button
          type="button"
          aria-expanded={guideOpen}
          aria-controls="dlss5-guide-panel"
          onClick={() => {
            sounds.tick();
            setGuideOpen((prev) => !prev);
          }}
          className="inline-flex items-center gap-1 text-[11px] font-bold cursor-pointer hover:underline"
          style={{ color: "var(--text-secondary)" }}
        >
          {guideOpen ? (
            <ChevronUp className="w-3.5 h-3.5" />
          ) : (
            <ChevronDown className="w-3.5 h-3.5" />
          )}
          <span>{t(lang, "dlss5.guideToggle")}</span>
        </button>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => {
              sounds.tick();
              api
                .openFolder(status.vault_dir)
                .catch((e) => onToast(formatBackendError(lang, e)));
            }}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-xl text-[11px] font-semibold cursor-pointer hover:brightness-110"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            <FolderOpen className="w-3 h-3" />
            <span>{t(lang, "dlss5.openVault")}</span>
          </button>

          {hasVaultFiles && (
            <button
              type="button"
              disabled={busy}
              onClick={handleClearClick}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-xl text-[11px] font-semibold cursor-pointer hover:brightness-110 disabled:opacity-40"
              style={
                confirmClear
                  ? {
                      background: "rgba(239, 68, 68, 0.16)",
                      border: "1px solid rgba(239, 68, 68, 0.45)",
                      color: "var(--danger)",
                    }
                  : {
                      background: "var(--bg-canvas)",
                      border: "1px solid var(--border-subtle)",
                      color: "var(--text-secondary)",
                    }
              }
            >
              {busyAction === "clear" ? (
                <Loader2 className="w-3 h-3 animate-spin" />
              ) : (
                <Trash2 className="w-3 h-3" />
              )}
              <span>
                {confirmClear
                  ? t(lang, "dlss5.clearConfirm")
                  : t(lang, "dlss5.clearVault")}
              </span>
            </button>
          )}
        </div>
      </div>

      {guideOpen && (
        <div
          id="dlss5-guide-panel"
          className="rounded-2xl p-3 space-y-2 text-[11px] leading-relaxed"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          <p>{t(lang, "dlss5.guideBody")}</p>
          <div className="flex flex-wrap gap-2 pt-0.5">
            {OFFICIAL_LINKS.map((link) => (
              <button
                key={link.url}
                type="button"
                onClick={() => {
                  sounds.tick();
                  api
                    .openExternalUrl(link.url)
                    .catch((e) => onToast(formatBackendError(lang, e)));
                }}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[11px] font-bold cursor-pointer hover:brightness-110"
                style={{
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-subtle)",
                  color: "var(--info)",
                }}
              >
                <ExternalLink className="w-3 h-3" />
                <span>{link.label}</span>
              </button>
            ))}
          </div>
        </div>
      )}
    </section>
  );
};
