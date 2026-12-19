import React, { useEffect, useRef, useState } from "react";
import { api, isWithin } from "../../lib/api";
import { useDialog } from "../../lib/dialog";
import { dumpsOf, gamesOf } from "../../lib/dumps";
import { startOn } from "../../lib/gridNav";
import {
  formatBackendError,
  t,
  tCount,
  type Lang,
  type TranslationKey,
} from "../../lib/i18n";
import {
  EMULATED_PLATFORMS,
  EMULATION_ENGINES,
  FIRST_CONSOLES,
  PLATFORMS,
  PLATFORM_TITLES,
  withConsole,
} from "../../lib/platforms";
import { sounds } from "../../lib/sounds";
import type {
  DiscoveredFolder,
  DumpFolder,
  InstallDrive,
  MangoConfig,
} from "../../types/mango";
import { Brand } from "../Brand";
import { ExperimentalPill } from "../ConsoleMark";
import { ChoiceRow } from "./ChoiceRow";
import { FolderStep } from "./FolderStep";
import { InstallStep } from "./InstallStep";
import { useFolderChoices } from "./useFolderChoices";

/** What the setup screens settle. */
export type SetupChoices = Pick<
  MangoConfig,
  "default_install_dir" | "dump_dirs" | "emulated_consoles" | "recomp_consoles" | "scan_dirs"
>;

interface SetupGuideProps {
  lang: Lang;
  config: MangoConfig;
  /** The screen shown, from 0. */
  step: number;
  onStep: (step: number) => void;
  onBack: () => void;
  onToggleLang: () => void;
  onFinish: (choices: SetupChoices) => void;
  onToast: (msg: string) => void;
}

const INSTALL = 0;
const DUMPS = 1;
const RECOMPS = 2;
const EMULATION = 3;
/** Title and description of each screen. The last one only comes when there is something to play. */
const SCREENS: [TranslationKey, TranslationKey][] = [
  ["setup.installTitle", "setup.installDesc"],
  ["setup.dumpsTitle", "setup.dumpsDesc"],
  ["setup.recompsTitle", "setup.recompsDesc"],
  ["setup.emulationTitle", "setup.emulationDesc"],
];

/** The recomps of a folder: "9 jeux · Mario Kart World, Super Mario Odyssey..." */
function recompsOf(lang: Lang, f: DiscoveredFolder): string {
  if (f.game_count === 0) return t(lang, "setup.noGame");
  const names = [...new Set(f.sample_games)].join(", ");
  const more = f.game_count > f.sample_games.length ? "..." : "";
  return `${tCount(lang, "setup.games", f.game_count)} · ${names}${more}`;
}

/**
 * The first launch, on the whole window: where games go, where the dumps are, which recomps are
 * already there, then which consoles to emulate, of those whose games were found. Every screen
 * comes settled, so that A is enough, and works without the folder picker, which a controller
 * cannot drive.
 */
export const SetupGuide: React.FC<SetupGuideProps> = ({
  lang,
  config,
  step,
  onStep,
  onBack,
  onToggleLang,
  onFinish,
  onToast,
}) => {
  const rootRef = useRef<HTMLDivElement | null>(null);
  const nextRef = useRef<HTMLButtonElement | null>(null);
  useDialog(rootRef);
  useEffect(() => {
    if (nextRef.current) startOn(nextRef.current);
  }, [step]);

  const [drives, setDrives] = useState<InstallDrive[]>([]);
  const [folder, setFolder] = useState(config.default_install_dir);
  const dumps = useFolderChoices<DumpFolder>();
  const recomps = useFolderChoices<DiscoveredFolder>();
  const { addFound: addDumpFound } = dumps;
  const { addFound: addRecompFound } = recomps;
  const [dumpsSearched, setDumpsSearched] = useState(false);
  const [recompsSearched, setRecompsSearched] = useState(false);
  const [emulated, setEmulated] = useState<string[]>(config.emulated_consoles);

  // Disks asleep take their time. What Mango finds only joins the screen that shows it, never the
  // choices of a player who went past it
  useEffect(() => {
    if (step !== INSTALL || drives.length > 0) return;
    let left = false;
    api
      .listInstallDrives()
      .then((found) => {
        if (left) return;
        setDrives(found);
        const first = found.find((d) => d.suggested);
        // Unless the player has picked a folder meanwhile
        if (first) setFolder((now) => (now === config.default_install_dir ? first.folder : now));
      })
      .catch(() => {});
    return () => {
      left = true;
    };
  }, [step, drives.length, config.default_install_dir]);

  // Started with the first screen, to be ready for the second
  const dumpSearch = useRef<Promise<DumpFolder[]> | null>(null);
  useEffect(() => {
    dumpSearch.current ??= api.discoverDumpFolders().catch(() => []);
  }, []);

  useEffect(() => {
    if (step !== DUMPS || dumpsSearched) return;
    let left = false;
    dumpSearch.current?.then((found) => {
      if (left) return;
      addDumpFound(found);
      setDumpsSearched(true);
    });
    return () => {
      left = true;
    };
  }, [step, dumpsSearched, addDumpFound]);

  useEffect(() => {
    if (step !== RECOMPS || recompsSearched) return;
    let left = false;
    (async () => {
      // One search at a time: two would fight for the same disks
      await dumpSearch.current;
      if (left) return;
      const found = await api.discoverRecompFolders().catch(() => []);
      if (left) return;
      addRecompFound(found);
      setRecompsSearched(true);
    })();
    return () => {
      left = true;
    };
  }, [step, recompsSearched, addRecompFound]);

  // The install folder may hold recomps already, under a name the search does not know
  useEffect(() => {
    if (step !== RECOMPS || !recompsSearched) return;
    let left = false;
    api
      .inspectRecompFolder(folder)
      .then((here) => {
        if (!left && here.game_count > 0) {
          addRecompFound([here], (a, b) => isWithin(a, b) || isWithin(b, a));
        }
      })
      .catch(() => {});
    return () => {
      left = true;
    };
  }, [step, recompsSearched, folder, addRecompFound]);

  const pickFolder = async (title: TranslationKey, onPicked: (dir: string) => unknown) => {
    const dir = await api.pickFolder(t(lang, title));
    if (!dir) return;
    sounds.tick();
    try {
      await onPicked(dir);
    } catch (e) {
      onToast(formatBackendError(lang, e));
    }
  };

  // The consoles Mango plays whose games are in the folders kept
  const playable = EMULATED_PLATFORMS.filter((p) =>
    dumps.kept.some((r) => r.found && gamesOf(r.found, p) > 0)
  );
  const toggleEmulation = (console: string) => {
    sounds.tick();
    setEmulated((list) => withConsole(list, console, !list.includes(console)));
  };
  const screens = playable.length > 0 ? SCREENS : SCREENS.slice(0, EMULATION);
  const last = step === screens.length - 1;

  const handleNext = () => {
    if (!last) {
      sounds.confirm();
      onStep(step + 1);
      return;
    }
    // A folder of the settings stays unless a screen listed it, or one holding it: the player
    // has answered for those. RecompLauncher's is there from the start, empty or not
    const settled = (dirs: string[], { rows, kept }: typeof dumps | typeof recomps) => [
      ...dirs.filter((d) => !rows.some((r) => isWithin(d, r.path))),
      ...kept.map((r) => r.path),
    ];
    onFinish({
      default_install_dir: folder,
      dump_dirs: settled(config.dump_dirs, dumps),
      scan_dirs: settled(config.scan_dirs, recomps),
      // The consoles of the recomps found show, beside the Switches
      recomp_consoles: PLATFORMS.filter(
        (p) =>
          (config.recomp_consoles ?? FIRST_CONSOLES).includes(p) ||
          recomps.kept.some((r) => r.found?.platforms?.includes(p))
      ),
      // Emulation of a console whose games were found
      emulated_consoles: emulated.filter((c) => (playable as string[]).includes(c)),
    });
  };

  // Going on with no folder skips the screen, and the button says so: at once for the dumps, and
  // while the disks are still searched for the recomps
  const skips =
    (step === DUMPS && dumps.kept.length === 0) ||
    (step === RECOMPS && !recompsSearched && recomps.kept.length === 0);
  const nextLabel: TranslationKey = skips
    ? "setup.skip"
    : last
      ? "setup.finish"
      : "setup.next";
  const [title, description] = SCREENS[step];

  return (
    <div
      ref={rootRef}
      role="dialog"
      aria-modal="true"
      aria-labelledby="setup-title"
      tabIndex={-1}
      className="fixed inset-0 z-40 flex flex-col overflow-hidden"
      style={{ background: "var(--bg-canvas)" }}
    >
      {/* The glow of the home screen, in Mango's colour */}
      <div
        className="pointer-events-none absolute inset-x-0 top-0 h-[420px] opacity-20 blur-3xl"
        style={{
          background:
            "radial-gradient(ellipse 65% 55% at 50% 10%, var(--accent-primary), transparent 75%)",
        }}
      />

      <header className="relative px-7 pt-5 pb-3 flex items-center justify-between shrink-0">
        <Brand subtitle={t(lang, "setup.title")} />
        <button
          type="button"
          onClick={onToggleLang}
          title={t(lang, "topbar.langToggleTitle")}
          className="px-2.5 py-1.5 rounded-full text-[11px] font-extrabold tracking-wide cursor-pointer hover:brightness-110"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          {lang.toUpperCase()}
        </button>
      </header>

      <main
        key={step}
        data-nav-grid=""
        className="relative flex-1 overflow-y-auto mango-scroll"
      >
        <div className="max-w-3xl mx-auto px-8 pt-[4vh] pb-5 flex flex-col gap-6 animate-fade-up">
          <div className="text-center space-y-2">
            <h2 id="setup-title" className="text-3xl font-extrabold tracking-tight">
              {t(lang, title)}
            </h2>
            <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
              {t(lang, description)}
            </p>
          </div>

          {step === INSTALL && (
            <InstallStep
              lang={lang}
              drives={drives}
              folder={folder}
              onChoose={(dir) => {
                sounds.tick();
                setFolder(dir);
              }}
              onPickFolder={() => pickFolder("set.pickDefaultInstall", setFolder)}
            />
          )}

          {step === DUMPS && (
            <FolderStep
              lang={lang}
              folders={dumps.rows.map(({ path, on, found }) => ({
                path,
                on,
                detail: found ? dumpsOf(lang, found) : t(lang, "setup.looking"),
              }))}
              searching={!dumpsSearched}
              onToggle={(path) => {
                sounds.tick();
                dumps.toggle(path);
              }}
              onPickFolder={() =>
                pickFolder("set.pickDumpDir", (dir) =>
                  dumps.addPicked(dir, api.inspectDumpFolder)
                )
              }
            />
          )}

          {step === RECOMPS && (
            <FolderStep
              lang={lang}
              folders={recomps.rows.map(({ path, on, found }) => ({
                path,
                on,
                detail: found ? recompsOf(lang, found) : t(lang, "setup.looking"),
              }))}
              searching={!recompsSearched}
              onToggle={(path) => {
                sounds.tick();
                recomps.toggle(path);
              }}
              onPickFolder={() =>
                pickFolder("set.pickScanDir", (dir) =>
                  recomps.addPicked(dir, api.inspectRecompFolder)
                )
              }
            />
          )}

          {step === EMULATION && (
            <div className={`grid gap-2.5 ${playable.length > 1 ? "sm:grid-cols-2" : ""}`}>
              {playable.map((console) => (
                <ChoiceRow
                  key={console}
                  title={PLATFORM_TITLES[console]}
                  detail={t(lang, "setup.emulatedWith", { engine: EMULATION_ENGINES[console] ?? "" })}
                  badge={<ExperimentalPill lang={lang} platform={console} />}
                  on={emulated.includes(console)}
                  onToggle={() => toggleEmulation(console)}
                />
              ))}
            </div>
          )}
        </div>
      </main>

      <footer
        className="relative px-7 py-3.5 flex items-center justify-between shrink-0"
        style={{
          background: "var(--bg-glass)",
          borderTop: "1px solid var(--border-subtle)",
        }}
      >
        <div
          role="img"
          aria-label={t(lang, "setup.step", { n: step + 1, total: screens.length })}
          className="flex items-center gap-2"
        >
          {screens.map(([key], i) => (
            <span
              key={key}
              className="h-2 rounded-full transition-all duration-200"
              style={{
                width: i === step ? 26 : 8,
                background: i === step ? "var(--accent-primary)" : "var(--border-strong)",
              }}
            />
          ))}
        </div>
        <div className="flex items-center gap-2.5">
          {step > 0 && (
            <button
              type="button"
              onClick={onBack}
              className="px-6 py-2.5 rounded-2xl text-sm font-bold cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-strong)",
              }}
            >
              {t(lang, "setup.back")}
            </button>
          )}
          <button
            ref={nextRef}
            type="button"
            onClick={handleNext}
            className="min-w-[136px] px-7 py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer hover:brightness-110"
            style={{ background: "var(--accent-gradient)" }}
          >
            {t(lang, nextLabel)}
          </button>
        </div>
      </footer>
    </div>
  );
};
