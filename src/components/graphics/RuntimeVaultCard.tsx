import React from "react";
import { Download, HardDriveDownload, Loader2, Package, Undo2, Upload } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";

import type { RuntimeOverview } from "../../types/mango";

interface RuntimeVaultCardProps {
  lang: Lang;
  runtimes: RuntimeOverview;
  busy: boolean;
  vaultHasAny: boolean;
  onHarvest: () => void;
  onImport: () => void;
  onDeployAll: () => void;
  /** Takes a modified DLL out of the vault and of the games, each with the one it had before */
  onGiveBack: (name: string) => void;
}

/** The shared DLSS / FSR 4 runtime vault: what it holds, collecting and deploying. */
export const RuntimeVaultCard: React.FC<RuntimeVaultCardProps> = ({
  lang,
  runtimes,
  busy: rtBusy,
  vaultHasAny,
  onHarvest: handleHarvestRuntimes,
  onImport: handleImportDll,
  onDeployAll: handleDeployAllRuntimes,
  onGiveBack,
}) => (
  <section
    className="rounded-3xl p-5 flex flex-wrap items-center justify-between gap-4"
    style={{
      background: "var(--bg-surface)",
      border: "1px solid var(--border-subtle)",
    }}
  >
    <div className="space-y-2 min-w-[260px] flex-1">
      <div className="flex items-center gap-2.5">
        <div
          className="w-8 h-8 rounded-2xl flex items-center justify-center"
          style={{
            background: "rgba(34, 197, 94, 0.16)",
            color: "var(--success)",
          }}
        >
          <Package className="w-4 h-4" />
        </div>
        <div>
          <h2 className="text-sm font-extrabold">
            {t(lang, "gfx.rtTitle")}
          </h2>
          <p
            className="text-[11px]"
            style={{ color: "var(--text-muted)" }}
          >
            {t(lang, "gfx.rtDesc")}
          </p>
        </div>
      </div>

      <div className="flex flex-wrap gap-2 pt-0.5">
        {[
          { label: "NVIDIA DLSS", info: runtimes.vault.dlss },
          { label: "DLSS Frame Gen", info: runtimes.vault.dlss_fg },
          { label: "AMD FSR 4", info: runtimes.vault.fsr4_upscaler },
        ].map((item) => (
          <span
            key={item.label}
            data-runtime-dll={item.info.name}
            className="px-2.5 py-1 rounded-full text-[11px] font-mono font-semibold"
            style={
              !item.info.present
                ? {
                    background: "var(--bg-canvas)",
                    color: "var(--text-muted)",
                    border: "1px solid var(--border-subtle)",
                  }
                : item.info.modified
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
            }
          >
            {item.label}:{" "}
            {item.info.present
              ? `${item.info.version || t(lang, "gfx.rtPresent")}${item.info.modified ? `, ${t(lang, "gfx.rtModified")}` : ""}`
              : t(lang, "gfx.rtMissing")}
          </span>
        ))}
      </div>
      {[runtimes.vault.dlss, runtimes.vault.dlss_fg, runtimes.vault.fsr4_loader, runtimes.vault.fsr4_upscaler, runtimes.vault.fsr4_fg]
        .filter((info) => info.present && info.modified)
        .map((info) => (
          <button
            key={info.name}
            type="button"
            data-give-back={info.name}
            onClick={() => onGiveBack(info.name)}
            disabled={rtBusy}
            className="flex items-center gap-1.5 text-[11px] font-bold cursor-pointer hover:underline disabled:opacity-40"
            style={{ color: "var(--text-secondary)" }}
          >
            <Undo2 className="w-3.5 h-3.5" />
            <span>{t(lang, "gfx.rtGiveBack", { name: info.name })}</span>
          </button>
        ))}
    </div>

    <div className="flex flex-wrap items-center gap-2">
      <button
        onClick={handleHarvestRuntimes}
        disabled={rtBusy}
        className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-strong)",
          color: "var(--text-primary)",
        }}
      >
        {rtBusy ? (
          <Loader2 className="w-3.5 h-3.5 animate-spin" />
        ) : (
          <HardDriveDownload className="w-3.5 h-3.5 text-[var(--info)]" />
        )}
        <span>{t(lang, "gfx.rtHarvest")}</span>
      </button>

      <button
        onClick={handleImportDll}
        disabled={rtBusy}
        className="px-3.5 py-2 rounded-2xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-strong)",
          color: "var(--text-primary)",
        }}
      >
        <Upload className="w-3.5 h-3.5 text-[var(--warning)]" />
        <span>{t(lang, "gfx.rtImport")}</span>
      </button>

      <button
        onClick={handleDeployAllRuntimes}
        disabled={rtBusy || !vaultHasAny}
        className="px-4 py-2 rounded-2xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-40"
        style={{
          background: "var(--info-gradient)",
        }}
      >
        <Download className="w-3.5 h-3.5" />
        <span>{t(lang, "gfx.rtDeployAll")}</span>
      </button>
    </div>
  </section>
);
