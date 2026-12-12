import React from "react";
import { HardDrive } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import { LINUX } from "../../lib/system";
import type { SystemDiagnostics } from "../../types/mango";

interface SystemStripProps {
  lang: Lang;
  sysDiag: SystemDiagnostics;
}

/** Mango's version and mode (portable or standard), its data folder, the GPU and runtimes. */
export const SystemStrip: React.FC<SystemStripProps> = ({
  lang,
  sysDiag,
}) => (
  <section
    className="rounded-2xl p-3.5 space-y-1.5 text-[11px]"
    style={{
      background: "var(--bg-canvas)",
      border: "1px solid var(--border-subtle)",
      color: "var(--text-secondary)",
    }}
  >
    <div className="flex items-center justify-between font-bold">
      <span className="flex items-center gap-1.5">
        <HardDrive className="w-3.5 h-3.5 text-[var(--info)]" />
        {t(lang, "set.systemStrip")} · v{sysDiag.mango_version}
      </span>
      <span
        className="px-2 py-0.5 rounded-full text-[10px]"
        style={{
          background: sysDiag.portable_mode
            ? "rgba(56,189,248,0.16)"
            : "var(--bg-surface)",
          color: sysDiag.portable_mode
            ? "var(--info)"
            : "var(--text-muted)",
        }}
      >
        {sysDiag.portable_mode
          ? t(lang, "set.portableMode")
          : t(lang, "set.standardMode")}
      </span>
    </div>
    <div className="font-mono truncate opacity-75 select-text">
      {sysDiag.data_dir}
    </div>
    {sysDiag.gpus.length > 0 && (
      <div className="truncate opacity-80">
        GPU: {sysDiag.gpus[0].name} ({sysDiag.gpus[0].driver_version}) ·{" "}
        Vulkan {sysDiag.vulkan_present ? "✓" : "✕"}
        {!LINUX && <> · VC++ {sysDiag.vcredist_present ? "✓" : "✕"}</>}
      </div>
    )}
  </section>
);
