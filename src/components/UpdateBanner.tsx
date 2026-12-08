import React, { useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Loader2,
  X,
} from "lucide-react";
import { t, type Lang } from "../lib/i18n";
import type { ProgressEvent } from "../types/mango";

interface UpdateBannerProps {
  lang: Lang;
  event: ProgressEvent;
  logs: string[];
  onDismiss: () => void;
}

export const UpdateBanner: React.FC<UpdateBannerProps> = ({
  lang,
  event,
  logs,
  onDismiss,
}) => {
  const [expanded, setExpanded] = useState(false);
  const pct = Math.round(event.progress * 100);

  return (
    <div
      className="fixed bottom-16 right-6 z-50 w-[390px] rounded-3xl overflow-hidden shadow-2xl animate-fade-up"
      style={{
        background: "var(--bg-surface)",
        border: "1px solid var(--border-strong)",
      }}
    >
      <div className="p-4 space-y-2.5">
        <div className="flex items-start justify-between gap-2">
          <div className="flex items-center gap-2.5 min-w-0">
            {event.error ? (
              <AlertCircle className="w-5 h-5 text-red-400 shrink-0" />
            ) : event.done ? (
              <CheckCircle2 className="w-5 h-5 text-emerald-400 shrink-0" />
            ) : (
              <Loader2 className="w-5 h-5 text-[#FF6B4A] animate-spin shrink-0" />
            )}
            <div className="min-w-0">
              <div className="text-sm font-bold truncate">{event.title}</div>
              <div
                className="text-xs truncate"
                style={{ color: "var(--text-secondary)" }}
              >
                {event.error || event.message}
              </div>
            </div>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {logs.length > 0 && (
              <button
                onClick={() => setExpanded((v) => !v)}
                className="p-1.5 rounded-full hover:bg-white/10 cursor-pointer"
                title={t(lang, "banner.showLogs")}
              >
                {expanded ? (
                  <ChevronDown className="w-4 h-4" />
                ) : (
                  <ChevronUp className="w-4 h-4" />
                )}
              </button>
            )}
            {(event.done || event.error) && (
              <button
                onClick={onDismiss}
                className="p-1.5 rounded-full hover:bg-white/10 cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            )}
          </div>
        </div>

        {/* Progress Bar */}
        <div className="flex items-center gap-2.5">
          <div
            className="flex-1 h-2 rounded-full overflow-hidden"
            style={{ background: "var(--bg-canvas)" }}
          >
            <div
              className="h-full rounded-full transition-all duration-200"
              style={{
                width: `${pct}%`,
                background: event.error
                  ? "#EF4444"
                  : event.done
                    ? "#22C55E"
                    : "linear-gradient(90deg, #38E8FF, #FF6B4A)",
              }}
            />
          </div>
          <span className="text-[11px] font-bold tabular-nums w-9 text-right">
            {pct}%
          </span>
        </div>
      </div>

      {expanded && logs.length > 0 && (
        <div
          className="px-4 py-3 max-h-40 overflow-y-auto mango-scroll font-mono text-[10px] space-y-0.5"
          style={{
            background: "var(--bg-canvas)",
            borderTop: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          {logs.slice(-40).map((line, i) => (
            <div key={i} className="break-all">
              {line}
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
