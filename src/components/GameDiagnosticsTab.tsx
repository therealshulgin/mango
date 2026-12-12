import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  Check,
  CheckCircle2,
  ClipboardCopy,
  Download,
  FileText,
  FolderOpen,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { api, formatBytes } from "../lib/api";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import { LINUX } from "../lib/system";
import type {
  GameEntry,
  GameLogsResponse,
  GameRuntimeStatus,
  SystemDiagnostics,
} from "../types/mango";

interface GameDiagnosticsTabProps {
  game: GameEntry;
  lang: Lang;
  onToast: (msg: string) => void;
}

export const GameDiagnosticsTab: React.FC<GameDiagnosticsTabProps> = ({
  game,
  lang,
  onToast,
}) => {
  const [sysDiag, setSysDiag] = useState<SystemDiagnostics | null>(null);
  const [runtimeStatus, setRuntimeStatus] = useState<GameRuntimeStatus | null>(
    null
  );
  const [vaultHasAny, setVaultHasAny] = useState(false);
  const [logs, setLogs] = useState<GameLogsResponse | null>(null);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);
  const [filter, setFilter] = useState<"all" | "error" | "warn">("all");
  const [loadingLogs, setLoadingLogs] = useState(true);
  const [copying, setCopying] = useState(false);
  const [copied, setCopied] = useState(false);
  const [deploying, setDeploying] = useState(false);
  const logSeqRef = useRef(0);
  const rtSeqRef = useRef(0);
  const copiedTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    api
      .getSystemDiagnostics()
      .then((sys) => {
        if (!cancelled) setSysDiag(sys);
      })
      .catch((e) => {
        if (!cancelled) onToast(formatBackendError(lang, e));
      });
    return () => {
      cancelled = true;
    };
  }, [lang, onToast]);

  const loadRuntimes = useCallback(async () => {
    const seq = ++rtSeqRef.current;
    try {
      const rtOverview = await api.inspectRuntimes();
      if (seq !== rtSeqRef.current) return;
      const match =
        rtOverview.games.find((g) => g.game_id === game.id) ?? null;
      setRuntimeStatus(match);
      setVaultHasAny(
        rtOverview.vault.dlss.present ||
          rtOverview.vault.dlss_fg.present ||
          rtOverview.vault.fsr4_upscaler.present
      );
    } catch (e) {
      if (seq === rtSeqRef.current) onToast(formatBackendError(lang, e));
    }
  }, [game.id, lang, onToast]);

  const loadLogs = useCallback(
    async (filePath: string | null) => {
      const seq = ++logSeqRef.current;
      setLoadingLogs(true);
      try {
        const logRes = await api.readGameLogs(game.id, filePath, 450);
        if (seq !== logSeqRef.current) return;
        setLogs(logRes);
        if (!filePath && logRes.selected_path) {
          setSelectedFile(logRes.selected_path);
        }
      } catch (e) {
        if (seq === logSeqRef.current) onToast(formatBackendError(lang, e));
      } finally {
        if (seq === logSeqRef.current) setLoadingLogs(false);
      }
    },
    [game.id, lang, onToast]
  );

  useEffect(() => {
    setSelectedFile(null);
    loadRuntimes();
    loadLogs(null);
  }, [game.id, loadRuntimes, loadLogs]);

  const filteredLines = useMemo(() => {
    if (!logs) return [];
    if (filter === "all") return logs.lines;
    return logs.lines.filter((l) => l.level === filter);
  }, [logs, filter]);

  const handleCopyReport = async () => {
    setCopying(true);
    try {
      const report = await api.buildDiagnosticReport(game.id);
      await navigator.clipboard.writeText(report);
      sounds.confirm();
      setCopied(true);
      onToast(t(lang, "diag.reportCopied"));
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
      copiedTimerRef.current = window.setTimeout(() => {
        setCopied(false);
        copiedTimerRef.current = null;
      }, 2400);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setCopying(false);
    }
  };

  const handleDeployToThisGame = async () => {
    setDeploying(true);
    try {
      const count = await api.deployRuntimesToGame(game.id, true, true, true);
      if (count > 0) {
        sounds.confirm();
        onToast(t(lang, "gfx.rtDeployedOne", { files: count }));
        await loadRuntimes();
      } else {
        onToast(t(lang, "gfx.rtVaultEmpty"));
      }
    } catch (e) {
      onToast(formatBackendError(lang, e));
    } finally {
      setDeploying(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* System & Runtime Health Card */}
      <div
        className="rounded-2xl p-3.5 space-y-3"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-bold">{t(lang, "diag.systemTitle")}</span>
          <button
            onClick={handleCopyReport}
            disabled={copying}
            className="px-3 py-1 rounded-full text-[11px] font-bold text-white flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
            style={{
              background: copied
                ? "var(--success-solid)"
                : "var(--info-gradient)",
            }}
          >
            {copying ? (
              <Loader2 className="w-3 h-3 animate-spin" />
            ) : copied ? (
              <Check className="w-3 h-3" />
            ) : (
              <ClipboardCopy className="w-3 h-3" />
            )}
            <span>{t(lang, "diag.copyReport")}</span>
          </button>
        </div>

        {sysDiag && (
          <div className="space-y-2 text-[11px]">
            {sysDiag.gpus.length > 0 && (
              <div
                className="font-mono truncate select-text"
                style={{ color: "var(--text-secondary)" }}
                title={sysDiag.gpus
                  .map((g) => `${g.name} (${g.driver_version})`)
                  .join(" | ")}
              >
                GPU: {sysDiag.gpus[0].name} ({sysDiag.gpus[0].driver_version})
              </div>
            )}

            <div className="flex flex-wrap gap-1.5">
              <span
                className="px-2 py-0.5 rounded-full font-semibold flex items-center gap-1"
                style={{
                  background: sysDiag.vulkan_present
                    ? "rgba(34,197,94,0.14)"
                    : "rgba(239,68,68,0.15)",
                  color: sysDiag.vulkan_present ? "var(--success)" : "var(--danger)",
                }}
              >
                {sysDiag.vulkan_present ? (
                  <CheckCircle2 className="w-3 h-3" />
                ) : (
                  <AlertCircle className="w-3 h-3" />
                )}
                {t(lang, "diag.vulkan")}
              </span>
              {!LINUX && (
                <span
                  className="px-2 py-0.5 rounded-full font-semibold flex items-center gap-1"
                  style={{
                    background: sysDiag.vcredist_present
                      ? "rgba(34,197,94,0.14)"
                      : "rgba(239,68,68,0.15)",
                    color: sysDiag.vcredist_present ? "var(--success)" : "var(--danger)",
                  }}
                >
                  {sysDiag.vcredist_present ? (
                    <CheckCircle2 className="w-3 h-3" />
                  ) : (
                    <AlertCircle className="w-3 h-3" />
                  )}
                  {t(lang, "diag.vcredist")}
                </span>
              )}

              {runtimeStatus?.supports_dlss && (
                <span
                  className="px-2 py-0.5 rounded-full font-mono font-semibold"
                  style={{
                    background: runtimeStatus.dlss.present
                      ? "rgba(34,197,94,0.14)"
                      : "rgba(245,158,11,0.14)",
                    color: runtimeStatus.dlss.present ? "var(--success)" : "var(--warning)",
                  }}
                >
                  DLSS{" "}
                  {runtimeStatus.dlss.present
                    ? runtimeStatus.dlss.version || "OK"
                    : t(lang, "gfx.rtMissing")}
                </span>
              )}

              {runtimeStatus?.supports_dlss_fg && (
                <span
                  className="px-2 py-0.5 rounded-full font-mono font-semibold"
                  style={{
                    background: runtimeStatus.dlss_fg.present
                      ? "rgba(34,197,94,0.14)"
                      : "rgba(148,163,184,0.14)",
                    color: runtimeStatus.dlss_fg.present
                      ? "var(--success)"
                      : "var(--text-muted)",
                  }}
                >
                  DLSS-G{" "}
                  {runtimeStatus.dlss_fg.present
                    ? runtimeStatus.dlss_fg.version || "OK"
                    : t(lang, "gfx.rtMissing")}
                </span>
              )}

              {runtimeStatus?.supports_fsr4 && (
                <span
                  className="px-2 py-0.5 rounded-full font-mono font-semibold"
                  style={{
                    background: runtimeStatus.fsr4.present
                      ? "rgba(34,197,94,0.14)"
                      : "rgba(148,163,184,0.14)",
                    color: runtimeStatus.fsr4.present
                      ? "var(--success)"
                      : "var(--text-muted)",
                  }}
                >
                  FSR 4{" "}
                  {runtimeStatus.fsr4.present
                    ? runtimeStatus.fsr4.version || "OK"
                    : t(lang, "gfx.rtMissing")}
                </span>
              )}
            </div>

            {runtimeStatus &&
              (runtimeStatus.supports_dlss || runtimeStatus.supports_fsr4) &&
              vaultHasAny && (
                <button
                  onClick={handleDeployToThisGame}
                  disabled={deploying}
                  className="mt-1 px-3 py-1.5 rounded-xl text-[11px] font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110 disabled:opacity-50"
                  style={{
                    background: "var(--bg-surface)",
                    border: "1px solid var(--border-strong)",
                    color: "var(--text-primary)",
                  }}
                >
                  {deploying ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Download className="w-3.5 h-3.5 text-[var(--accent-text)]" />
                  )}
                  <span>{t(lang, "gfx.rtDeployOne")}</span>
                </button>
              )}
          </div>
        )}
      </div>

      {/* Log Viewer */}
      <div className="space-y-2.5">
        <div className="flex items-center justify-between gap-2">
          <div className="text-xs font-bold flex items-center gap-1.5">
            <FileText className="w-3.5 h-3.5 text-[var(--info)]" />
            <span>{t(lang, "diag.logsTitle")}</span>
          </div>
          <div className="flex items-center gap-1.5">
            {game.logs_dir && (
              <button
                type="button"
                onClick={() =>
                  api
                    .openFolder(game.logs_dir!)
                    .catch((e) => onToast(formatBackendError(lang, e)))
                }
                className="px-2.5 py-1 rounded-full text-[10px] font-semibold flex items-center gap-1 cursor-pointer hover:brightness-110"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                  color: "var(--text-secondary)",
                }}
              >
                <FolderOpen className="w-3 h-3" />
                <span>{t(lang, "diag.openLogsFolder")}</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => loadLogs(selectedFile)}
              disabled={loadingLogs}
              title={t(lang, "diag.refresh")}
              aria-label={t(lang, "diag.refresh")}
              className="p-1.5 rounded-full cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <RefreshCw
                className={`w-3 h-3 ${loadingLogs ? "animate-spin" : ""}`}
              />
            </button>
          </div>
        </div>

        {logs && logs.files.length > 0 ? (
          <>
            <div className="flex flex-wrap items-center gap-2">
              <select
                value={selectedFile || logs.files[0].path}
                onChange={(e) => {
                  const p = e.target.value;
                  setSelectedFile(p);
                  loadLogs(p);
                }}
                className="flex-1 min-w-[140px] px-3 py-1.5 rounded-xl text-xs font-mono outline-none cursor-pointer"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                  color: "var(--text-primary)",
                }}
              >
                {logs.files.map((f) => (
                  <option key={f.path} value={f.path}>
                    {f.name} ({formatBytes(f.size_bytes, lang)})
                  </option>
                ))}
              </select>

              <div className="flex gap-1">
                {(
                  [
                    {
                      id: "all",
                      label: `${t(lang, "diag.filterAll")} (${logs.lines.length})`,
                    },
                    {
                      id: "error",
                      label: `${t(lang, "diag.filterErrors")} (${logs.error_count})`,
                    },
                    {
                      id: "warn",
                      label: `${t(lang, "diag.filterWarns")} (${logs.warn_count})`,
                    },
                  ] as const
                ).map((tab) => (
                  <button
                    key={tab.id}
                    onClick={() => {
                      sounds.tick();
                      setFilter(tab.id);
                    }}
                    className="px-2.5 py-1 rounded-full text-[10px] font-bold cursor-pointer"
                    style={
                      filter === tab.id
                        ? {
                            background:
                              tab.id === "error"
                                ? "var(--danger-solid)"
                                : tab.id === "warn"
                                  ? "var(--warning-solid)"
                                  : "var(--accent-solid)",
                            color: "#fff",
                          }
                        : {
                            background: "var(--bg-canvas)",
                            color: "var(--text-secondary)",
                            border: "1px solid var(--border-subtle)",
                          }
                    }
                  >
                    {tab.label}
                  </button>
                ))}
              </div>
            </div>

            <div
              className="rounded-2xl p-3 max-h-[340px] overflow-y-auto mango-scroll font-mono text-[10px] leading-relaxed space-y-0.5 select-text"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {filteredLines.length === 0 ? (
                <div
                  className="py-4 text-center"
                  style={{ color: "var(--text-muted)" }}
                >
                  -
                </div>
              ) : (
                filteredLines.map((line) => (
                  <div
                    key={line.line_no}
                    className="flex gap-2 break-all"
                    style={{
                      color:
                        line.level === "error"
                          ? "var(--danger)"
                          : line.level === "warn"
                            ? "var(--warning)"
                            : "var(--text-secondary)",
                    }}
                  >
                    <span className="opacity-40 select-none shrink-0 w-8 text-right tabular-nums">
                      {line.line_no}
                    </span>
                    <span className="flex-1 flex items-start gap-1">
                      {line.level === "error" && (
                        <AlertCircle className="w-3 h-3 shrink-0 mt-0.5" />
                      )}
                      {line.level === "warn" && (
                        <AlertTriangle className="w-3 h-3 shrink-0 mt-0.5" />
                      )}
                      <span>{line.text}</span>
                    </span>
                  </div>
                ))
              )}
            </div>
          </>
        ) : (
          <div
            className="rounded-2xl p-5 text-xs text-center"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-muted)",
            }}
          >
            {loadingLogs ? (
              <Loader2 className="w-4 h-4 animate-spin mx-auto" />
            ) : (
              t(lang, "diag.noLogs")
            )}
          </div>
        )}
      </div>
    </div>
  );
};
