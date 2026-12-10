import React from "react";
import { Cpu, Download, SlidersHorizontal } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import type { GameGraphicsPreview, RuntimeOverview } from "../../types/mango";

interface GameCompatibilityPanelProps {
  lang: Lang;
  previews: GameGraphicsPreview[];
  busy: boolean;
  runtimeByGameId: Map<string, RuntimeOverview["games"][number]>;
  vaultHasAny: boolean;
  onToggleGameGlobal: (gameId: string, enabled: boolean) => Promise<void>;
  onDeployOne: (gameId: string) => void;
}

/** What the global graphics settings change in each game, and its DLSS / FSR runtimes. */
export const GameCompatibilityPanel: React.FC<GameCompatibilityPanelProps> = ({
  lang,
  previews,
  busy: rtBusy,
  runtimeByGameId,
  vaultHasAny,
  onToggleGameGlobal,
  onDeployOne: handleDeployOneGame,
}) => (
  <aside
    className="xl:col-span-4 rounded-3xl p-5 space-y-4 xl:sticky xl:top-6"
    style={{
      background: "var(--bg-surface)",
      border: "1px solid var(--border-subtle)",
    }}
  >
    <div className="flex items-center gap-2.5">
      <div
        className="w-8 h-8 rounded-2xl flex items-center justify-center"
        style={{
          background: "rgba(167, 139, 250, 0.16)",
          color: "var(--violet)",
        }}
      >
        <Cpu className="w-4 h-4" />
      </div>
      <div>
        <h2 className="text-sm font-extrabold">
          {t(lang, "gfx.gamesPanelTitle")}
        </h2>
        <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
          {t(lang, "gfx.gamesPanelDesc")}
        </p>
      </div>
    </div>

    <div
      className="rounded-2xl px-3.5 py-2.5 text-[11px] leading-relaxed flex items-start gap-2"
      style={{
        background: "var(--bg-canvas)",
        border: "1px solid var(--border-subtle)",
        color: "var(--text-secondary)",
      }}
    >
      <SlidersHorizontal className="w-3.5 h-3.5 mt-0.5 text-[var(--accent-text)] shrink-0" />
      <span>{t(lang, "gfx.autoLaunchNote")}</span>
    </div>

    <div className="space-y-2.5">
      {previews.map((p) => {
        const rt = runtimeByGameId.get(p.game_id);
        return (
          <div
            key={p.game_id}
            className="rounded-2xl p-3.5 space-y-2"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="text-xs font-bold truncate">
                  {p.game_name}
                </div>
                <div
                  className="text-[10px] font-semibold uppercase tracking-wider"
                  style={{ color: "var(--text-muted)" }}
                >
                  {p.platform}
                </div>
              </div>

              {p.has_ini && (
                <button
                  onClick={() => {
                    sounds.tick();
                    onToggleGameGlobal(p.game_id, !p.use_global_graphics);
                  }}
                  className="px-2.5 py-1 rounded-full text-[10px] font-extrabold uppercase tracking-wider cursor-pointer transition-all shrink-0"
                  style={
                    p.use_global_graphics
                      ? {
                          background: "rgba(34, 197, 94, 0.16)",
                          color: "var(--success)",
                          border: "1px solid rgba(34, 197, 94, 0.35)",
                        }
                      : {
                          background: "var(--bg-surface)",
                          color: "var(--text-muted)",
                          border: "1px solid var(--border-strong)",
                        }
                  }
                >
                  {p.use_global_graphics
                    ? t(lang, "gfx.globalOn")
                    : t(lang, "gfx.globalOff")}
                </button>
              )}
            </div>

            {/* Per-game DLSS / FSR DLL chips */}
            {rt && (rt.supports_dlss || rt.supports_fsr4) && (
              <div className="flex flex-wrap items-center gap-1">
                {rt.supports_dlss && (
                  <span
                    className="px-2 py-0.5 rounded-md text-[10px] font-mono font-semibold"
                    style={
                      rt.dlss.present
                        ? {
                            background: "rgba(34,197,94,0.12)",
                            color: "var(--success)",
                          }
                        : {
                            background: "rgba(245,158,11,0.12)",
                            color: "var(--warning)",
                          }
                    }
                  >
                    DLSS{" "}
                    {rt.dlss.present
                      ? rt.dlss.version
                        ? `v${rt.dlss.version.split(".").slice(0, 3).join(".")}`
                        : "OK"
                      : "-"}
                  </span>
                )}
                {rt.supports_dlss_fg && (
                  <span
                    className="px-2 py-0.5 rounded-md text-[10px] font-mono font-semibold"
                    style={
                      rt.dlss_fg.present
                        ? {
                            background: "rgba(34,197,94,0.12)",
                            color: "var(--success)",
                          }
                        : {
                            background: "var(--bg-surface)",
                            color: "var(--text-muted)",
                          }
                    }
                  >
                    FG {rt.dlss_fg.present ? "OK" : "-"}
                  </span>
                )}
                {rt.supports_fsr4 && (
                  <span
                    className="px-2 py-0.5 rounded-md text-[10px] font-mono font-semibold"
                    style={
                      rt.fsr4.present
                        ? {
                            background: "rgba(34,197,94,0.12)",
                            color: "var(--success)",
                          }
                        : {
                            background: "var(--bg-surface)",
                            color: "var(--text-muted)",
                          }
                    }
                  >
                    FSR4 {rt.fsr4.present ? "OK" : "-"}
                  </span>
                )}
                {vaultHasAny && rt.target_dir_exists && (
                  <button
                    onClick={() => handleDeployOneGame(p.game_id)}
                    disabled={rtBusy}
                    title={t(lang, "gfx.rtDeployOne")}
                    className="ml-auto p-1 rounded-md hover:bg-[var(--hover-bg)] cursor-pointer text-[var(--info)]"
                  >
                    <Download className="w-3 h-3" />
                  </button>
                )}
              </div>
            )}

            {!p.has_ini ? (
              <div
                className="text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                {t(lang, "gfx.noIni")}
              </div>
            ) : !p.ini_exists ? (
              <div
                className="text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                {t(lang, "gfx.iniNotReady")}
              </div>
            ) : !p.use_global_graphics ? (
              <div
                className="text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                {t(lang, "gfx.excluded")}
              </div>
            ) : p.overrides.length === 0 ? (
              <div
                className="text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                {t(lang, "gfx.noActiveOverrides")}
              </div>
            ) : (
              <div className="flex flex-wrap gap-1 pt-0.5">
                {p.overrides.map(([k, v]) => (
                  <span
                    key={k}
                    className="px-2 py-0.5 rounded-lg text-[10px] font-mono font-semibold"
                    style={{
                      background: "rgba(255, 107, 74, 0.14)",
                      color: "var(--accent-text)",
                    }}
                  >
                    {k.includes("/") ? k.split("/")[1] : k}={v}
                  </span>
                ))}
              </div>
            )}
          </div>
        );
      })}
    </div>
  </aside>
);
