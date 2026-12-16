import React, { useEffect, useState } from "react";
import { CheckCircle2, Hammer, Loader2, Terminal, Trash2, XCircle } from "lucide-react";
import { api } from "../../lib/api";
import { formatBackendError, t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import { LINUX, PROGRAM_EXTENSIONS } from "../../lib/system";
import type { GameEntry, LinuxGameOptions, ProtonTestResult } from "../../types/mango";

interface AdvancedTabProps {
  game: GameEntry;
  lang: Lang;
  editName: string;
  setEditName: React.Dispatch<React.SetStateAction<string>>;
  editExe: string;
  setEditExe: React.Dispatch<React.SetStateAction<string>>;
  editArgs: string;
  setEditArgs: React.Dispatch<React.SetStateAction<string>>;
  editRepo: string;
  setEditRepo: React.Dispatch<React.SetStateAction<string>>;
  confirmRemove: boolean;
  linuxOptions?: LinuxGameOptions;
  onChangeLinuxOptions?: (next: LinuxGameOptions) => void;
  onSaveAdvanced: () => void;
  onOpenPrepare: () => void;
  onRemoveClick: () => void;
  onToast?: (msg: string) => void;
}

const GAMESCOPE_FPS_CHOICES: readonly (number | null)[] = [null, 30, 40, 60, 90];

/**
 * The advanced tab: the game's name, executable, launch arguments and repository, optional
 * Linux / Steam Deck tweaks, its preparation to run again, and its removal from the library.
 */
export const AdvancedTab: React.FC<AdvancedTabProps> = ({
  game,
  lang,
  editName,
  setEditName,
  editExe,
  setEditExe,
  editArgs,
  setEditArgs,
  editRepo,
  setEditRepo,
  confirmRemove,
  linuxOptions,
  onChangeLinuxOptions,
  onSaveAdvanced: handleSaveAdvanced,
  onOpenPrepare,
  onRemoveClick: handleRemoveClick,
  onToast,
}) => {
  const [testingProton, setTestingProton] = useState(false);
  const [protonResult, setProtonResult] = useState<ProtonTestResult | null>(null);
  const exeDirty = editExe.trim() !== game.exe_path.trim();

  useEffect(() => {
    setProtonResult(null);
  }, [game.id, editExe]);

  const mangohud = Boolean(linuxOptions?.mangohud);
  const gamescopeFps = linuxOptions?.gamescope_fps ?? null;

  const updateLinux = (patch: Partial<LinuxGameOptions>) => {
    if (!onChangeLinuxOptions) return;
    sounds.tick();
    onChangeLinuxOptions({
      mangohud,
      gamescope_fps: gamescopeFps,
      ...patch,
    });
  };

  const handleTestProton = async () => {
    sounds.tick();
    setTestingProton(true);
    try {
      const res = await api.testProtonLaunch(game.id);
      setProtonResult(res);
    } catch (e) {
      onToast?.(formatBackendError(lang, e));
    } finally {
      setTestingProton(false);
    }
  };

  const protonMessage = (res: ProtonTestResult): string => {
    switch (res.detail) {
      case "ready":
        return t(lang, "linux.protonReady", { name: res.runtime_name || "Proton" });
      case "native_binary":
        return t(lang, "linux.protonNative");
      case "proton_not_found":
        return t(lang, "linux.protonMissing");
      case "proton_disabled":
        return t(lang, "linux.protonDisabled");
      case "proton_script_missing":
        return t(lang, "linux.protonScriptMissing");
      case "prefix_not_writable":
        return t(lang, "linux.protonPrefixReadonly");
      case "executable_missing":
        return t(lang, "linux.protonExeMissing");
      default:
        return t(lang, "linux.protonFailed");
    }
  };

  return (
  <div className="space-y-4">
    <div className="space-y-1.5">
      <label className="text-xs font-semibold">
        {t(lang, "drawer.displayName")}
      </label>
      <input
        value={editName}
        onChange={(e) => setEditName(e.target.value)}
        className="w-full px-3.5 py-2 rounded-xl text-sm outline-none"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      />
    </div>

    <div className="space-y-1.5">
      <label className="text-xs font-semibold">
        {t(lang, "drawer.executable")}
      </label>
      <div className="flex gap-2">
        <input
          value={editExe}
          onChange={(e) => setEditExe(e.target.value)}
          className="flex-1 px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-subtle)",
          }}
        />
        <button
          onClick={async () => {
            const p = await api.pickFile(t(lang, "drawer.pickExe"), PROGRAM_EXTENSIONS);
            if (p) setEditExe(p);
          }}
          className="px-3 py-2 rounded-xl text-xs font-semibold cursor-pointer"
          style={{
            background: "var(--bg-canvas)",
            border: "1px solid var(--border-strong)",
          }}
        >
          {t(lang, "drawer.browse")}
        </button>
      </div>
    </div>

    <div className="space-y-1.5">
      <label className="text-xs font-semibold">
        {t(lang, "drawer.launchArgs")}{" "}
        <span
          className="font-normal"
          style={{ color: "var(--text-muted)" }}
        >
          {t(lang, "drawer.launchArgsHint")}
        </span>
      </label>
      <input
        value={editArgs}
        onChange={(e) => setEditArgs(e.target.value)}
        placeholder="--play"
        className="w-full px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      />
    </div>

    <div className="space-y-1.5">
      <label className="text-xs font-semibold">
        {t(lang, "drawer.repoLabel")} (GitHub <code>owner/repo</code> /{" "}
        <code>forgejo:host/owner/repo</code>)
      </label>
      <input
        value={editRepo}
        onChange={(e) => setEditRepo(e.target.value)}
        placeholder="valentderah/totk-pc-recomp"
        className="w-full px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      />
    </div>

    <button
      onClick={handleSaveAdvanced}
      className="w-full py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer"
      style={{
        background:
          "var(--accent-gradient)",
      }}
    >
      {t(lang, "drawer.saveChanges")}
    </button>

    {LINUX && onChangeLinuxOptions && (
      <div
        data-linux-game-tweaks="true"
        className="rounded-2xl p-3.5 space-y-3"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <div className="text-xs font-extrabold">{t(lang, "linux.gameTweaksTitle")}</div>

        <label className="flex items-center justify-between gap-3 cursor-pointer">
          <span className="text-xs font-semibold">{t(lang, "linux.mangohud")}</span>
          <input
            type="checkbox"
            data-linux-mangohud="true"
            checked={mangohud}
            onChange={(e) => updateLinux({ mangohud: e.target.checked })}
            className="w-4 h-4 accent-[#FF6B4A] cursor-pointer"
          />
        </label>

        <div className="space-y-1.5">
          <div className="text-xs font-semibold">{t(lang, "linux.gamescopeFps")}</div>
          <div className="flex flex-wrap gap-1.5">
            {GAMESCOPE_FPS_CHOICES.map((fps) => {
              const active = gamescopeFps === fps;
              return (
                <button
                  key={fps === null ? "auto" : String(fps)}
                  type="button"
                  onClick={() => updateLinux({ gamescope_fps: fps })}
                  className="px-2.5 py-1 rounded-full text-[11px] font-bold cursor-pointer transition-all"
                  style={
                    active
                      ? { background: "var(--accent-solid)", color: "#fff" }
                      : {
                          background: "var(--bg-surface)",
                          color: "var(--text-secondary)",
                          border: "1px solid var(--border-subtle)",
                        }
                  }
                >
                  {fps === null ? t(lang, "linux.fpsAuto") : `${fps} FPS`}
                </button>
              );
            })}
          </div>
        </div>

        {game.adapter !== "emulated" && (
          <div className="space-y-2 pt-1">
            <button
              type="button"
              disabled={testingProton || exeDirty}
              data-linux-test-proton="true"
              onClick={() => void handleTestProton()}
              className="w-full py-2 px-3 rounded-xl text-xs font-bold flex items-center justify-center gap-1.5 cursor-pointer disabled:opacity-50"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-strong)",
              }}
            >
              {testingProton ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Terminal className="w-3.5 h-3.5 text-[var(--info)]" />
              )}
              <span>{t(lang, "linux.testProton")}</span>
            </button>
            {protonResult && (
              <div
                className="text-[11px] flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl"
                style={{
                  background: protonResult.ok
                    ? "rgba(34, 197, 94, 0.12)"
                    : "rgba(239, 68, 68, 0.12)",
                  color: protonResult.ok ? "var(--success)" : "var(--danger)",
                }}
              >
                {protonResult.ok ? (
                  <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                ) : (
                  <XCircle className="w-3.5 h-3.5 shrink-0" />
                )}
                <span>{protonMessage(protonResult)}</span>
              </div>
            )}
          </div>
        )}
      </div>
    )}

    {game.prepare_program && (
      <button
        onClick={onOpenPrepare}
        className="w-full py-2.5 rounded-2xl text-xs font-bold flex items-center justify-center gap-2 cursor-pointer hover:brightness-110"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-strong)",
        }}
      >
        <Hammer className="w-3.5 h-3.5 text-[var(--warning)]" />
        <span>{t(lang, "drawer.rebuildBtn")}</span>
      </button>
    )}

    <div
      className="pt-4 mt-4 flex items-center justify-between"
      style={{ borderTop: "1px solid var(--border-subtle)" }}
    >
      <div className="text-xs" style={{ color: "var(--text-muted)" }}>
        {t(lang, "drawer.removeDesc")}
      </div>
      <button
        type="button"
        onClick={handleRemoveClick}
        className={`px-3.5 py-1.5 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all shrink-0 ${
          confirmRemove
            ? "bg-red-600 text-white"
            : "text-[var(--danger)] bg-red-500/10 hover:bg-red-500/20"
        }`}
      >
        <Trash2 className="w-3.5 h-3.5" />
        <span>
          {confirmRemove
            ? t(lang, "drawer.removeConfirm")
            : t(lang, "drawer.removeBtn")}
        </span>
      </button>
    </div>
  </div>
  );
};
