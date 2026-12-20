import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Check, Loader2, Save, SlidersHorizontal } from "lucide-react";
import { api, baseName } from "../lib/api";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { own } from "../lib/own";
import { sounds } from "../lib/sounds";
import type { GameEntry, SettingDef } from "../types/mango";

interface IniSettingsEditorProps {
  game: GameEntry;
  lang: Lang;
}

function buildFallbackSchema(lang: Lang): SettingDef[] {
  return [
    {
      id: "fullscreen",
      label: t(lang, "ini.fallbackFullscreen"),
      group: t(lang, "ini.fallbackDisplay"),
      help: t(lang, "ini.fallbackFullscreenHelp"),
      choices: [
        {
          label: t(lang, "ini.fallbackWindowed"),
          set: { "display/fullscreen": "0" },
        },
        {
          label: t(lang, "ini.fallbackFullscreen"),
          set: { "display/fullscreen": "1" },
        },
      ],
      defaults: { "display/fullscreen": "1" },
    },
    {
      id: "fps_limit",
      label: t(lang, "ini.fallbackFps"),
      group: t(lang, "ini.fallbackPerf"),
      help: t(lang, "ini.fallbackFpsHelp"),
      choices: [
        { label: "30", set: { "frame rate/fps_limit": "30" } },
        { label: "60", set: { "frame rate/fps_limit": "60" } },
        { label: "90", set: { "frame rate/fps_limit": "90" } },
        { label: "120", set: { "frame rate/fps_limit": "120" } },
        {
          label: t(lang, "ini.fallbackDisplayRate"),
          set: { "frame rate/fps_limit": "display" },
        },
      ],
      defaults: { "frame rate/fps_limit": "60" },
    },
    {
      id: "vk_present",
      label: t(lang, "gfx.vsync"),
      group: t(lang, "ini.fallbackDisplay"),
      choices: [
        {
          label: t(lang, "gfx.fastMailbox"),
          set: { "display/vk_present": "mailbox" },
        },
        {
          label: t(lang, "ini.fallbackEnabledFifo"),
          set: { "display/vk_present": "fifo" },
        },
        {
          label: t(lang, "ini.fallbackDisabled"),
          set: { "display/vk_present": "immediate" },
        },
      ],
      defaults: { "display/vk_present": "mailbox" },
    },
    {
      id: "hdr",
      label: t(lang, "gfx.hdr"),
      group: t(lang, "ini.fallbackDisplay"),
      choices: [
        { label: t(lang, "gfx.off"), set: { "display/hdr": "0" } },
        { label: t(lang, "gfx.on"), set: { "display/hdr": "1" } },
      ],
      defaults: { "display/hdr": "0" },
    },
  ];
}

export const IniSettingsEditor: React.FC<IniSettingsEditorProps> = ({
  game,
  lang,
}) => {
  // By file: a game may keep its settings in several
  const [iniValues, setIniValues] = useState<Record<string, Record<string, string>>>({});
  const [pending, setPending] = useState<Record<string, Record<string, string>>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [savedBanner, setSavedBanner] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const savedTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (savedTimerRef.current !== null) {
        window.clearTimeout(savedTimerRef.current);
      }
    };
  }, []);

  const schema: SettingDef[] = useMemo(() => {
    if (game.settings_schema && game.settings_schema.length > 0) {
      return game.settings_schema;
    }
    if (
      game.ini_path &&
      (game.adapter === "totk_recomp" || game.adapter === "dkb_recomp")
    ) {
      return buildFallbackSchema(lang);
    }
    return [];
  }, [game.settings_schema, game.ini_path, game.adapter, lang]);

  const readAll = useCallback(async () => {
    const others = schema.map((def) => def.file).filter((file): file is string => Boolean(file));
    const files = [...new Set([...(game.ini_path ? [game.ini_path] : []), ...others])];
    const values = await Promise.all(files.map(async (file) => [file, await api.readIni(file)] as const));
    return Object.fromEntries(values);
  }, [game.ini_path, schema]);

  useEffect(() => {
    if (!game.ini_path) {
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setPending({});
    setError(null);
    readAll()
      .then((values) => {
        if (!cancelled) setIniValues(values);
      })
      .catch((e) => {
        if (!cancelled) setError(formatBackendError(lang, e));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [game.ini_path, lang, readAll]);

  const fileOf = (def: SettingDef): string => def.file ?? game.ini_path ?? "";

  const currentVal = (def: SettingDef, rawKey: string): string => {
    const lc = rawKey.toLowerCase();
    const bare = lc.includes("/") ? lc.split("/")[1] : lc;
    const changed = own(pending, fileOf(def)) ?? {};
    const values = own(iniValues, fileOf(def)) ?? {};
    return own(changed, rawKey) ?? own(values, lc) ?? own(values, bare) ?? own(def.defaults, rawKey) ?? "";
  };

  const selectChoice = (def: SettingDef, setMap: Record<string, string>) => {
    sounds.tick();
    const file = fileOf(def);
    setPending((prev) => ({ ...prev, [file]: { ...prev[file], ...setMap } }));
    setSavedBanner(false);
  };

  const handleSave = async () => {
    if (!game.ini_path || Object.keys(pending).length === 0) return;
    setSaving(true);
    setError(null);
    try {
      for (const [file, changes] of Object.entries(pending)) await api.writeIni(file, changes);
      setIniValues(await readAll());
      setPending({});
      setSavedBanner(true);
      sounds.confirm();
      if (savedTimerRef.current !== null) {
        window.clearTimeout(savedTimerRef.current);
      }
      savedTimerRef.current = window.setTimeout(() => {
        setSavedBanner(false);
        savedTimerRef.current = null;
      }, 2500);
    } catch (e) {
      setError(formatBackendError(lang, e));
    } finally {
      setSaving(false);
    }
  };

  if (!game.ini_path) {
    return (
      <div
        className="rounded-2xl p-5 text-sm text-center"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
          color: "var(--text-secondary)",
        }}
      >
        <SlidersHorizontal className="w-6 h-6 mx-auto mb-2 opacity-50" />
        {t(lang, "ini.none")}
      </div>
    );
  }

  if (loading) {
    return (
      <div className="flex items-center justify-center py-8 gap-2 text-sm opacity-75">
        <Loader2 className="w-4 h-4 animate-spin" />
        <span>
          {t(lang, "ini.reading", {
            file: baseName(game.ini_path),
          })}
        </span>
      </div>
    );
  }

  const hasChanges = Object.keys(pending).length > 0;

  // Group settings cleanly
  const groups = new Map<string, SettingDef[]>();
  for (const s of schema) {
    const g = s.group || t(lang, "ini.quickGroup");
    if (!groups.has(g)) groups.set(g, []);
    groups.get(g)!.push(s);
  }

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div
          className="text-xs font-mono truncate max-w-[300px] select-text"
          style={{ color: "var(--text-muted)" }}
          title={game.ini_path}
        >
          {baseName(game.ini_path)}
        </div>

        <button
          onClick={handleSave}
          disabled={!hasChanges || saving}
          className="px-3.5 py-1.5 rounded-full text-xs font-bold flex items-center gap-1.5 transition-all cursor-pointer disabled:opacity-40"
          style={{
            background: savedBanner
              ? "var(--success-solid)"
              : "var(--accent-gradient)",
            color: "#fff",
          }}
        >
          {saving ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin" />
          ) : savedBanner ? (
            <Check className="w-3.5 h-3.5" />
          ) : (
            <Save className="w-3.5 h-3.5" />
          )}
          <span>
            {savedBanner
              ? t(lang, "ini.saved")
              : hasChanges
                ? t(lang, "ini.saveCount", {
                    count: Object.keys(pending).length,
                  })
                : t(lang, "ini.upToDate")}
          </span>
        </button>
      </div>

      {error && (
        <div className="text-xs text-[var(--danger)] bg-red-500/10 border border-red-500/20 rounded-xl px-3 py-2 select-text">
          {error}
        </div>
      )}

      {Array.from(groups.entries()).map(([groupName, items]) => (
        <div key={groupName} className="space-y-2.5">
          <div
            className="text-[11px] font-bold uppercase tracking-wider px-1"
            style={{ color: "var(--text-muted)" }}
          >
            {groupName}
          </div>
          {items.map((def) => {
            const firstKey = Object.keys(def.choices[0]?.set || {})[0];
            const activeChoiceIdx = def.choices.findIndex((ch) =>
              Object.keys(ch.set).length > 0 &&
              Object.entries(ch.set).every(
                ([k, v]) => currentVal(def, k).toLowerCase() === v.toLowerCase()
              )
            );
            return (
              <div
                key={def.id}
                className="rounded-2xl p-3.5 space-y-2"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <div className="text-sm font-semibold">{def.label}</div>
                    {def.help && (
                      <div
                        className="text-[11px] leading-snug mt-0.5"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {def.help}
                      </div>
                    )}
                  </div>
                </div>

                {def.choices.length <= 5 ? (
                  <div className="flex flex-wrap gap-1.5 pt-1">
                    {def.choices.map((ch, idx) => {
                      const selected = idx === activeChoiceIdx;
                      return (
                        <button
                          key={ch.label}
                          onClick={() => selectChoice(def, ch.set)}
                          className="px-3 py-1 rounded-full text-xs font-semibold transition-all cursor-pointer"
                          style={
                            selected
                              ? {
                                  background: "var(--accent-solid)",
                                  color: "#fff",
                                }
                              : {
                                  background: "var(--bg-surface)",
                                  color: "var(--text-secondary)",
                                  border: "1px solid var(--border-subtle)",
                                }
                          }
                        >
                          {ch.label}
                        </button>
                      );
                    })}
                  </div>
                ) : (
                  <select
                    value={activeChoiceIdx}
                    onChange={(e) => {
                      const ch = def.choices[Number(e.target.value)];
                      if (ch) selectChoice(def, ch.set);
                    }}
                    className="w-full px-3 py-1.5 rounded-xl text-xs font-semibold outline-none cursor-pointer"
                    style={{
                      background: "var(--bg-surface)",
                      color: "var(--text-primary)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    {activeChoiceIdx < 0 && (
                      <option value={-1} disabled>
                        {t(lang, "ini.unknownValue")}
                      </option>
                    )}
                    {def.choices.map((ch, idx) => (
                      <option key={ch.label + firstKey} value={idx}>
                        {ch.label}
                      </option>
                    ))}
                  </select>
                )}
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
};
