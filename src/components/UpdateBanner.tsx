import React, { useEffect, useRef, useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  ClipboardCopy,
  Loader2,
  Square,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { topDialog } from "../lib/dialog";
import { startOn } from "../lib/gridNav";
import { formatBackendError, progressText, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { ProgressEvent } from "../types/mango";

interface UpdateBannerProps {
  lang: Lang;
  event: ProgressEvent;
  logs: string[];
  onDismiss: () => void;
  /** Stops the preparation going on: it may take all the processor for an hour. False when it
   * could not. */
  onStop: () => Promise<boolean>;
  onToast: (msg: string) => void;
}

/** The time a build has left, rounded up the further it is: a builder's pace is not that even. */
function timeLeft(lang: Lang, seconds: number): string {
  if (seconds < 60) return t(lang, "banner.lastMinute");
  let minutes = Math.ceil(seconds / 60);
  if (minutes > 60) minutes = Math.ceil(minutes / 10) * 10;
  else if (minutes > 10) minutes = Math.ceil(minutes / 5) * 5;
  const h = String(Math.floor(minutes / 60));
  const m = minutes % 60;
  const time =
    minutes < 60
      ? t(lang, "banner.minutes", { m: String(minutes) })
      : m === 0
        ? t(lang, "banner.wholeHours", { h })
        : t(lang, "banner.hours", { h, mm: String(m).padStart(2, "0") });
  return t(lang, "banner.timeLeft", { time });
}

export const UpdateBanner: React.FC<UpdateBannerProps> = ({
  lang,
  event,
  logs,
  onDismiss,
  onStop,
  onToast,
}) => {
  const [expanded, setExpanded] = useState(false);
  // Asked twice: a slip on the button, or on the cross of the window, would lose an hour of building
  const [asking, setAsking] = useState<"stop" | "close" | null>(null);
  // The program it runs ends at once, the files being put in place first
  const [stopping, setStopping] = useState(false);
  const goOnRef = useRef<HTMLButtonElement | null>(null);
  const over = event.done || Boolean(event.error);
  const building = event.stage === "build" && !over;
  useEffect(() => {
    const off = api.onClosing(() => setAsking("close"));
    return () => {
      off.then((stop) => stop()).catch(() => {});
    };
  }, []);
  useEffect(() => {
    setAsking(null);
    setStopping(false);
  }, [event.game_id, over]);
  // With a controller, the question takes the place of the button that asked it
  useEffect(() => {
    if (asking && goOnRef.current && !topDialog()) startOn(goOnRef.current);
  }, [asking]);
  const handleStop = async () => {
    setStopping(true);
    if (!(await onStop())) setStopping(false);
  };
  // The time left as last told, counted down until the builder tells it again
  const [told, setTold] = useState<{ seconds: number; at: number } | null>(null);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const seconds = building ? event.seconds_left : null;
    setTold(seconds == null ? null : { seconds, at: Date.now() });
    setNow(Date.now());
  }, [building, event]);
  useEffect(() => {
    if (!told) return;
    const tick = window.setInterval(() => setNow(Date.now()), 15000);
    return () => window.clearInterval(tick);
  }, [told]);
  const secondsLeft = told ? told.seconds - (now - told.at) / 1000 : 0;
  // Past its estimate, a build says nothing rather than something wrong
  const left = told && secondsLeft > 0 ? timeLeft(lang, secondsLeft) : null;
  // A report of the failure, for an issue on the project's page
  const [reporting, setReporting] = useState(false);
  const handleReport = async () => {
    setReporting(true);
    try {
      await navigator.clipboard.writeText(await api.failureReport(event.game_id));
      sounds.confirm();
      onToast(t(lang, "banner.reportCopied"));
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setReporting(false);
    }
  };
  const pct = Math.round(event.progress * 100);
  const toggleLabel = t(lang, expanded ? "banner.hideLogs" : "banner.showLogs");
  // Worded on each render: a language change shows at once, even on a finished operation
  const text =
    event.error || (stopping ? t(lang, "banner.stopping") : progressText(lang, event));
  // Something left to the player: shown whole, apart from a success
  const warning = !event.error && event.warning;

  return (
    <div
      role="status"
      aria-live="polite"
      data-nav-menu="banner"
      className="fixed bottom-16 right-6 z-[60] w-[390px] max-w-[calc(100vw-3rem)] rounded-3xl overflow-hidden shadow-2xl animate-fade-up"
      style={{
        background: "var(--bg-surface)",
        border: "1px solid var(--border-strong)",
      }}
    >
      <div className="p-4 space-y-2.5">
        <div className="flex items-start justify-between gap-2">
          <div className="flex items-start gap-2.5 min-w-0">
            {event.error ? (
              <AlertCircle className="w-5 h-5 text-[var(--danger)] shrink-0 mt-0.5" />
            ) : warning ? (
              <AlertCircle className="w-5 h-5 text-[var(--warning)] shrink-0 mt-0.5" />
            ) : event.done ? (
              <CheckCircle2 className="w-5 h-5 text-[var(--success)] shrink-0 mt-0.5" />
            ) : (
              <Loader2 className="w-5 h-5 text-[var(--accent-text)] animate-spin shrink-0 mt-0.5" />
            )}
            <div className="min-w-0">
              <div className="text-sm font-bold truncate">{event.title}</div>
              <div
                className={
                  event.error
                    ? "text-xs break-words whitespace-pre-wrap select-text max-h-24 overflow-y-auto mango-scroll"
                    : warning
                      ? "text-xs break-words select-text"
                      : "text-xs truncate"
                }
                style={{
                  color: event.error ? "var(--danger)" : "var(--text-secondary)",
                }}
                title={text}
              >
                {text}
              </div>
            </div>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {building && !asking && !stopping && (
              <button
                type="button"
                onClick={() => setAsking("stop")}
                title={t(lang, "banner.stop")}
                aria-label={t(lang, "banner.stop")}
                className="p-1.5 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
              >
                <Square className="w-4 h-4" />
              </button>
            )}
            {event.error && event.reportable && (
              <button
                type="button"
                onClick={() => void handleReport()}
                disabled={reporting}
                title={t(lang, "banner.report")}
                aria-label={t(lang, "banner.report")}
                className="p-1.5 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer disabled:opacity-50"
              >
                <ClipboardCopy className="w-4 h-4" />
              </button>
            )}
            {logs.length > 0 && (
              <button
                type="button"
                onClick={() => setExpanded((v) => !v)}
                className="p-1.5 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
                title={toggleLabel}
                aria-label={toggleLabel}
                aria-expanded={expanded}
              >
                {expanded ? (
                  <ChevronDown className="w-4 h-4" />
                ) : (
                  <ChevronUp className="w-4 h-4" />
                )}
              </button>
            )}
            {over && (
              <button
                type="button"
                onClick={onDismiss}
                title={t(lang, "common.close")}
                aria-label={t(lang, "common.close")}
                className="p-1.5 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            )}
          </div>
        </div>

        {asking && !over && (
          <div className="flex items-center justify-between gap-2 text-xs font-semibold">
            <span>{t(lang, asking === "close" ? "banner.closeAsk" : "banner.stopAsk")}</span>
            <span className="flex items-center gap-1.5 shrink-0">
              <button
                ref={goOnRef}
                type="button"
                onClick={() => {
                  if (asking === "close") api.stayOpen().catch(() => {});
                  setAsking(null);
                }}
                className="px-3 py-1 rounded-full font-bold cursor-pointer hover:brightness-110"
                style={{ background: "var(--bg-canvas)", border: "1px solid var(--border-subtle)" }}
              >
                {t(lang, "banner.stopNo")}
              </button>
              <button
                type="button"
                onClick={() => {
                  if (asking === "close") api.closeMango().catch(() => {});
                  else handleStop();
                  setAsking(null);
                }}
                className="px-3 py-1 rounded-full font-bold text-white cursor-pointer hover:brightness-110"
                style={{ background: "var(--danger-solid)" }}
              >
                {t(lang, asking === "close" ? "banner.closeYes" : "banner.stopYes")}
              </button>
            </span>
          </div>
        )}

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
                  ? "var(--danger-solid)"
                  : warning
                    ? "var(--warning-solid)"
                    : event.done
                    ? "var(--success-solid)"
                    : "linear-gradient(90deg, #38E8FF, #FF6B4A)",
              }}
            />
          </div>
          <span className="text-[11px] font-bold tabular-nums w-9 text-right">
            {pct}%
          </span>
        </div>
        {left && (
          <div
            className="text-[11px] font-semibold"
            style={{ color: "var(--text-secondary)" }}
          >
            {left}
          </div>
        )}
      </div>

      {expanded && logs.length > 0 && (
        <div
          className="px-4 py-3 max-h-40 overflow-y-auto mango-scroll font-mono text-[10px] space-y-0.5 select-text"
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
