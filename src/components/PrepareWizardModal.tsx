import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  Check,
  Cpu,
  File,
  FolderOpen,
  FolderPlus,
  Hammer,
  Loader2,
  Sparkles,
  X,
} from "lucide-react";
import { api, baseName, samePath } from "../lib/api";
import { lastTries } from "../hooks/usePreparation";
import { own } from "../lib/own";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { DumpCandidate, GameEntry, PrepareInputSpec, PrepareRoom } from "../types/mango";

/** Gigabytes as Windows counts them: what is needed rounded up, what is left rounded down. */
const gigabytes = (bytes: number, up: boolean) => String(up ? Math.ceil(bytes / 2 ** 30) : Math.floor(bytes / 2 ** 30));

interface PrepareWizardModalProps {
  game: GameEntry;
  /** What its preparation takes, in the catalog's words: said instead of the project's own label. */
  note?: string;
  lang: Lang;
  busy?: boolean;
  /** Dump folders from the settings, searched (subfolders included) to fill in the inputs. */
  dumpDirs: string[];
  onAddDumpDir: () => void;
  onClose: () => void;
  onStartPrepare: (
    game: GameEntry,
    inputs: Record<string, string>,
    optionIds: string[]
  ) => void;
  /** Starts the game as it is: one prepared for its release before, whose last preparation did not go
   * through, or that the player built without Mango. */
  onPlayAsItIs?: (game: GameEntry) => void;
}

export const PrepareWizardModal: React.FC<PrepareWizardModalProps> = ({
  game,
  note,
  lang,
  busy = false,
  dumpDirs,
  onAddDumpDir,
  onClose,
  onStartPrepare,
  onPlayAsItIs,
}) => {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  // Prepared for this release before, or built by something else: the build there may still play (P-3)
  const preparedForThis = Boolean(game.prepared_version) && game.prepared_version === game.installed_version;
  const playable = Boolean(onPlayAsItIs) && (preparedForThis || Boolean(game.looks_built));
  useDialog(dialogRef);
  const [inputs, setInputs] = useState<Record<string, string>>(
    () => lastTries.get(game.id)?.inputs ?? {}
  );
  const [checkedOptions, setCheckedOptions] = useState<Set<string>>(() => {
    const before = lastTries.get(game.id)?.options;
    const last = game.prepare_choice?.options ?? {};
    const initial = new Set<string>();
    for (const opt of game.prepare_options || []) {
      // One made for a maker's card waits to know the PC's cards (below)
      const checked = before ? before.includes(opt.id) : own(last, opt.id) ?? (opt.default_checked && !opt.gpu);
      if (checked) initial.add(opt.id);
    }
    return initial;
  });

  // Rows Mango can look for (not a project's own file such as a firmware folder)
  const searchable = useMemo(
    () =>
      (game.prepare_inputs || []).some(
        (s) => s.role !== "other" && s.role !== "runtime"
      ),
    [game.prepare_inputs]
  );
  // The files of the last preparation come with those found
  const toSearch = searchable || Boolean(game.prepare_choice);
  const dumpKey = dumpDirs.join("\n");
  const [candidates, setCandidates] = useState<Record<string, DumpCandidate[]>>({});
  const [searching, setSearching] = useState(toSearch);
  // A disk short of room, said once: pressed again, the preparation starts all the same
  const [room, setRoom] = useState<PrepareRoom | null>(null);
  const [measuring, setMeasuring] = useState(false);
  useEffect(() => setRoom(null), [inputs]);
  // Open, and what is chosen now: measured, the disk is told of only for these choices, in this window
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);
  const chosen = useRef({ inputs, checkedOptions });
  chosen.current = { inputs, checkedOptions };

  // An option made for one maker's card (DLSS for NVIDIA's) is checked of itself only where the PC has
  // one, unless the player chose before
  const touched = useRef(false);
  useEffect(() => {
    let current = true;
    const forCards = (game.prepare_options || []).filter((opt) => opt.gpu);
    if (!forCards.length || lastTries.get(game.id)?.options) return;
    void api
      .gpuVendors()
      .then((vendors) => {
        if (!current || touched.current) return;
        const last = game.prepare_choice?.options ?? {};
        setCheckedOptions((prev) => {
          const next = new Set(prev);
          for (const opt of forCards) {
            if (own(last, opt.id) === undefined && opt.default_checked && vendors.includes((opt.gpu ?? "").toLowerCase())) {
              next.add(opt.id);
            }
          }
          return next;
        });
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [game.id, game.prepare_options, game.prepare_choice]);

  // Look for the player's files in their dump folders, and fill in the rows found for sure
  useEffect(() => {
    if (!toSearch) return;
    let cancelled = false;
    setSearching(true);
    api
      .findDumpCandidates(game.id)
      .then((found) => {
        if (cancelled) return;
        setCandidates(found);
        setInputs((prev) => {
          let next = prev;
          for (const [id, list] of Object.entries(found)) {
            const best = list[0];
            // A computed key in a literal is an own property, even for "__proto__"
            if (best?.confident && !(own(next, id) ?? "").trim()) {
              next = { ...next, [id]: best.path };
            }
          }
          return next;
        });
      })
      .catch(() => {
        if (!cancelled) setCandidates({});
      })
      .finally(() => {
        if (!cancelled) setSearching(false);
      });
    return () => {
      cancelled = true;
    };
  }, [game.id, toSearch, dumpKey]);

  const foundLabel = (c: DumpCandidate) => {
    if (c.reason === "emulator") {
      return t(lang, "prep.foundEmulator", { name: c.source || "" });
    }
    if (c.reason === "last") return t(lang, "prep.foundLast");
    const reason =
      c.reason === "verified"
        ? t(lang, "prep.reasonVerified")
        : c.reason === "id"
          ? t(lang, "prep.reasonId")
          : c.reason === "file"
            ? t(lang, "prep.reasonFile")
            : c.reason === "keys"
              ? t(lang, "prep.reasonKeys")
              : t(lang, "prep.reasonName");
    return t(lang, "prep.found", { reason });
  };

  const pickCandidate = (spec: PrepareInputSpec, c: DumpCandidate) => {
    sounds.tick();
    setInputs((prev) => ({ ...prev, [spec.id]: c.path }));
  };

  // What an engine of Mango's does without now: the Wii's key, which Dolphin has
  const [spared, setSpared] = useState<Set<string>>(() => new Set());
  useEffect(() => {
    if (!(game.prepare_inputs || []).some((spec) => spec.spared_by)) return;
    let cancelled = false;
    api
      .sparedInputs(game.id)
      .then((ids) => {
        if (!cancelled) setSpared(new Set(ids));
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [game.id, game.prepare_inputs]);

  /** Asked for by its project, or by a file chosen on another row: the keys of an encrypted image. */
  const isNeeded = (spec: PrepareInputSpec) =>
    !spec.optional ||
    (!spared.has(spec.id) &&
      Object.entries(spec.needed_for ?? {}).some(([id, kinds]) =>
        kinds.some((kind) => (own(inputs, id) ?? "").trim().toLowerCase().endsWith(`.${kind}`))
      ));

  const allRequiredFilled = (game.prepare_inputs || []).every(
    (spec) => !isNeeded(spec) || (own(inputs, spec.id) ?? "").trim()
  );

  const pickInputFile = async (spec: PrepareInputSpec) => {
    const exts = spec.extensions.length > 0 ? spec.extensions : ["*"];
    const picked = await api.pickFile(spec.label.slice(0, 60), exts);
    if (picked) {
      sounds.tick();
      setInputs((prev) => ({ ...prev, [spec.id]: picked }));
    }
  };

  const pickInputFolder = async (spec: PrepareInputSpec) => {
    const picked = await api.pickFolder(spec.label.slice(0, 60));
    if (picked) {
      sounds.tick();
      setInputs((prev) => ({ ...prev, [spec.id]: picked }));
    }
  };

  const toggleOption = (id: string) => {
    sounds.tick();
    touched.current = true;
    setCheckedOptions((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const handleLaunchPrepare = async () => {
    if (!allRequiredFilled || busy || measuring) return;
    const asked = chosen.current;
    if (!room) {
      setMeasuring(true);
      const found = await api.prepareRoom(game.id, inputs).catch(() => null);
      // Closed meanwhile, or chosen otherwise: nothing starts (B-2, RU-03)
      if (!open.current) return;
      setMeasuring(false);
      if (chosen.current.inputs !== asked.inputs || chosen.current.checkedOptions !== asked.checkedOptions) return;
      if (found && found.free < found.needed) {
        sounds.tick();
        setRoom(found);
        return;
      }
    }
    sounds.confirm();
    onStartPrepare(game, inputs, Array.from(checkedOptions));
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-6 bg-black/65 backdrop-blur-sm"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="prepare-modal-title"
        tabIndex={-1}
        className="w-full max-w-2xl max-h-[86vh] flex flex-col rounded-3xl overflow-hidden shadow-2xl animate-fade-up"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div
          className="px-6 py-4 flex items-center justify-between gap-3 shrink-0"
          style={{
            background: `linear-gradient(135deg, ${game.accent_color}25 0%, transparent 75%)`,
            borderBottom: "1px solid var(--border-subtle)",
          }}
        >
          <div className="flex items-center gap-3 min-w-0">
            <div
              className="w-10 h-10 rounded-2xl flex items-center justify-center text-white shrink-0"
              style={{
                background: "var(--warning-gradient)",
              }}
            >
              <Hammer className="w-5 h-5" />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <h2
                  id="prepare-modal-title"
                  className="text-base font-extrabold truncate"
                >
                  {t(lang, "prep.title")} - {game.name}
                </h2>
              </div>
              <p
                className="text-xs line-clamp-2"
                style={{ color: "var(--text-secondary)" }}
              >
                {note || game.prepare_label || t(lang, "prep.subtitle")}
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            title={t(lang, "common.close")}
            aria-label={t(lang, "common.close")}
            className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer shrink-0"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body */}
        <div className="p-6 overflow-y-auto mango-scroll flex-1 space-y-5">
          {/* Required & Optional Inputs */}
          {game.prepare_inputs && game.prepare_inputs.length > 0 && (
            <section className="space-y-3">
              <div className="flex items-center justify-between gap-2">
                <div
                  className="text-[11px] font-extrabold uppercase tracking-wider"
                  style={{ color: "var(--text-muted)" }}
                >
                  {t(lang, "prep.inputsTitle")}
                </div>
                {searching ? (
                  <div
                    className="flex items-center gap-1.5 text-[11px] font-semibold"
                    style={{ color: "var(--text-muted)" }}
                  >
                    <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--info)]" />
                    <span>{t(lang, "prep.searching")}</span>
                  </div>
                ) : searchable &&
                  dumpDirs.length > 0 &&
                  Object.keys(candidates).length === 0 ? (
                  <div
                    className="text-[11px] font-semibold"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {t(lang, "prep.nothingFound")}
                  </div>
                ) : null}
              </div>

              {searchable && !searching && dumpDirs.length === 0 && (
                <div
                  className="rounded-2xl px-4 py-3 flex flex-wrap items-center justify-between gap-3"
                  style={{
                    background: "rgba(56, 189, 248, 0.08)",
                    border: "1px solid rgba(56, 189, 248, 0.25)",
                  }}
                >
                  <p
                    className="text-xs leading-relaxed flex-1 min-w-[220px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {t(lang, "prep.dumpTip")}
                  </p>
                  <button
                    type="button"
                    onClick={onAddDumpDir}
                    className="px-3.5 py-1.5 rounded-full text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer shrink-0 hover:brightness-110"
                    style={{ background: "var(--accent-solid)" }}
                  >
                    <FolderPlus className="w-3.5 h-3.5" />
                    <span>{t(lang, "prep.addDumpDir")}</span>
                  </button>
                </div>
              )}

              {game.prepare_inputs.map((spec) => {
                const value = own(inputs, spec.id) ?? "";
                const found = own(candidates, spec.id) ?? [];
                const current = value ? found.find((c) => samePath(c.path, value)) : undefined;
                const others = found.filter((c) => !samePath(c.path, value)).slice(0, 3);
                // Why the wizard opens after an update: a file of the last time is not there any more
                const last = own(game.prepare_choice?.inputs, spec.id);
                const gone = !value && !searching && last && !found.some((c) => samePath(c.path, last));
                return (
                  <div
                    key={spec.id}
                    className="rounded-2xl p-4 space-y-2.5"
                    style={{
                      background: "var(--bg-canvas)",
                      border: value
                        ? "1px solid rgba(34, 197, 139, 0.4)"
                        : "1px solid var(--border-subtle)",
                    }}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <p className="text-xs font-semibold leading-relaxed">
                          {spec.label}
                        </p>
                        {spared.has(spec.id) && !value && (
                          <p className="text-[11px] leading-relaxed" style={{ color: "var(--text-secondary)" }}>
                            {t(lang, "prep.sparedBy")}
                          </p>
                        )}
                      </div>
                      <span
                        className="px-2 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider shrink-0"
                        style={
                          !isNeeded(spec)
                            ? {
                                background: "var(--bg-surface)",
                                color: "var(--text-muted)",
                              }
                            : {
                                background: "rgba(255, 107, 74, 0.16)",
                                color: "var(--accent-text)",
                              }
                        }
                      >
                        {isNeeded(spec)
                          ? t(lang, "prep.required")
                          : t(lang, "prep.optional")}
                      </span>
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                      <input
                        value={value}
                        onChange={(e) =>
                          setInputs((prev) => ({
                            ...prev,
                            [spec.id]: e.target.value,
                          }))
                        }
                        placeholder={t(lang, "prep.pathPlaceholder")}
                        className="flex-1 min-w-[200px] px-3 py-2 rounded-xl text-xs font-mono outline-none"
                        style={{
                          background: "var(--bg-surface)",
                          border: "1px solid var(--border-subtle)",
                        }}
                      />

                      {spec.accepts_file && (
                        <button
                          onClick={() => pickInputFile(spec)}
                          className="px-3 py-2 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
                          style={{
                            background: "var(--bg-surface)",
                            border: "1px solid var(--border-strong)",
                          }}
                        >
                          <File className="w-3.5 h-3.5 text-[var(--info)]" />
                          <span>{t(lang, "prep.pickFile")}</span>
                        </button>
                      )}

                      {spec.accepts_folder && (
                        <button
                          onClick={() => pickInputFolder(spec)}
                          className="px-3 py-2 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer hover:brightness-110"
                          style={{
                            background: "var(--bg-surface)",
                            border: "1px solid var(--border-strong)",
                          }}
                        >
                          <FolderOpen className="w-3.5 h-3.5 text-[var(--warning)]" />
                          <span>{t(lang, "prep.pickFolder")}</span>
                        </button>
                      )}
                    </div>

                    {gone && (
                      <div
                        className="flex items-center gap-1.5 text-[11px] font-semibold text-[var(--warning)] min-w-0"
                        title={last}
                      >
                        <AlertCircle className="w-3.5 h-3.5 shrink-0" />
                        <span className="truncate">{t(lang, "prep.lastGone", { name: baseName(last) })}</span>
                      </div>
                    )}

                    {current && (
                      <div className="flex items-center gap-1.5 text-[11px] font-semibold text-[var(--success)] min-w-0">
                        <Check className="w-3.5 h-3.5 shrink-0" />
                        <span className="font-bold truncate" title={current.path}>
                          {baseName(current.path)}
                        </span>
                        <span className="shrink-0">· {foundLabel(current)}</span>
                      </div>
                    )}

                    {others.length > 0 && (
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span
                          className="text-[11px] font-semibold"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {value ? t(lang, "prep.alsoFound") : t(lang, "prep.foundSome")}
                        </span>
                        {others.map((c) => (
                          <button
                            key={c.path}
                            type="button"
                            title={c.path}
                            onClick={() => pickCandidate(spec, c)}
                            className="px-2.5 py-1 rounded-full text-[11px] font-semibold flex items-center gap-1 cursor-pointer hover:brightness-110 max-w-[280px]"
                            style={{
                              background: "var(--bg-surface)",
                              border: "1px solid var(--border-strong)",
                            }}
                          >
                            {c.folder ? (
                              <FolderOpen className="w-3 h-3 shrink-0 text-[var(--warning)]" />
                            ) : (
                              <File className="w-3 h-3 shrink-0 text-[var(--info)]" />
                            )}
                            <span className="truncate">
                              {c.source ? `${baseName(c.path)} · ${c.source}` : baseName(c.path)}
                            </span>
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                );
              })}
            </section>
          )}

          {/* Optional Build Flags (DLSS, FSR 4, etc.) */}
          {game.prepare_options && game.prepare_options.length > 0 && (
            <section className="space-y-2.5">
              <div
                className="text-[11px] font-extrabold uppercase tracking-wider"
                style={{ color: "var(--text-muted)" }}
              >
                {t(lang, "prep.optionsTitle")}
              </div>

              <div className="space-y-2">
                {game.prepare_options.map((opt) => {
                  const checked = checkedOptions.has(opt.id);
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      role="checkbox"
                      aria-checked={checked}
                      onClick={() => toggleOption(opt.id)}
                      className="w-full text-left rounded-2xl p-3.5 flex items-start gap-3 cursor-pointer transition-all hover:brightness-105"
                      style={{
                        background: "var(--bg-canvas)",
                        border: checked
                          ? "1px solid rgba(255, 107, 74, 0.45)"
                          : "1px solid var(--border-subtle)",
                      }}
                    >
                      <div
                        className="w-5 h-5 rounded-md flex items-center justify-center mt-0.5 shrink-0 transition-colors"
                        style={
                          checked
                            ? {
                                background:
                                  "var(--accent-gradient)",
                                color: "#fff",
                              }
                            : {
                                background: "var(--bg-surface)",
                                border: "1px solid var(--border-strong)",
                              }
                        }
                      >
                        {checked && <Check className="w-3.5 h-3.5" />}
                      </div>

                      <div className="min-w-0 flex-1 space-y-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-xs font-bold">{opt.label}</span>
                          {opt.gpu && (
                            <span
                              className="px-2 py-0.5 rounded-full text-[9px] font-extrabold uppercase tracking-wider flex items-center gap-1"
                              style={
                                opt.gpu.toLowerCase() === "nvidia"
                                  ? {
                                      background: "rgba(34, 197, 94, 0.16)",
                                      color: "var(--success)",
                                    }
                                  : {
                                      background: "rgba(239, 68, 68, 0.16)",
                                      color: "var(--danger)",
                                    }
                              }
                            >
                              <Cpu className="w-2.5 h-2.5" />
                              {opt.gpu.toUpperCase()}
                            </span>
                          )}
                        </div>
                        {opt.note && (
                          <p
                            className="text-[11px] leading-snug"
                            style={{ color: "var(--text-muted)" }}
                          >
                            {opt.note}
                          </p>
                        )}
                      </div>
                    </button>
                  );
                })}
              </div>
            </section>
          )}
        </div>

        {/* Footer */}
        <div
          className="px-6 py-4 flex flex-wrap items-center justify-between gap-2.5 shrink-0"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <div className="text-xs font-semibold text-[var(--warning)]" role={room ? "alert" : undefined}>
            {busy
              ? t(lang, "prep.busy")
              : room
                ? t(lang, "prep.lowSpace", {
                    disk: room.disk,
                    needed: gigabytes(room.needed, true),
                    free: gigabytes(room.free, false),
                  })
                : null}
          </div>

          <div className="flex items-center gap-2.5 ml-auto">
            {playable && (
              <button
                type="button"
                onClick={() => {
                  sounds.confirm();
                  onPlayAsItIs?.(game);
                }}
                disabled={busy || measuring}
                className="px-4 py-2 rounded-2xl text-xs font-bold cursor-pointer hover:brightness-110 disabled:opacity-40"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                {t(lang, "prep.playAnyway")}
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              className="px-4 py-2 rounded-2xl text-xs font-bold cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-canvas)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {t(lang, "prep.cancel")}
            </button>

            <button
              type="button"
              onClick={() => void handleLaunchPrepare()}
              disabled={!allRequiredFilled || busy || measuring}
              className="px-5 py-2 rounded-2xl text-xs font-extrabold text-white flex items-center gap-1.5 cursor-pointer hover:brightness-110 shadow-md disabled:opacity-40"
              style={{
                background: "var(--accent-gradient)",
              }}
            >
              {measuring ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Sparkles className="w-3.5 h-3.5" />}
              <span>{room ? t(lang, "prep.startAnyway") : t(lang, "prep.start")}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
