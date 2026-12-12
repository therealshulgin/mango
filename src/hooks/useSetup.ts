import React, { useCallback, useState } from "react";
import type { SetupChoices } from "../components/setup/SetupGuide";
import type { MainTab } from "../components/TopBar";
import { sounds } from "../lib/sounds";
import type { GameEntry, MangoConfig } from "../types/mango";
import type { PersistConfig } from "./useSettingsActions";

interface UseSetupParams {
  config: MangoConfig;
  configLoaded: boolean;
  configRef: React.RefObject<MangoConfig>;
  library: GameEntry[];
  persistConfig: PersistConfig;
  setActiveTab: React.Dispatch<React.SetStateAction<MainTab>>;
}

/** The first launch: its screens stay open until they are done, then lead to the games. */
export function useSetup({
  config,
  configLoaded,
  configRef,
  library,
  persistConfig,
  setActiveTab,
}: UseSetupParams) {
  const [step, setStep] = useState(0);
  // Even when the settings could not be saved: the next launch asks again, this one is over
  const [closed, setClosed] = useState(false);

  const back = useCallback(() => {
    if (step === 0) return;
    sounds.back();
    setStep(step - 1);
  }, [step]);

  const finish = (choices: SetupChoices) => {
    const prev = configRef.current;
    const next: MangoConfig = { ...prev, ...choices, setup_done: true };
    sounds.launch();
    setClosed(true);
    // Nothing to play yet: the catalog has it
    if (library.length === 0 && next.scan_dirs.length === 0 && next.emulated_consoles.length === 0) {
      setActiveTab("catalog");
    }
    persistConfig(next, JSON.stringify(next.scan_dirs) !== JSON.stringify(prev.scan_dirs));
  };

  return { open: configLoaded && !config.setup_done && !closed, step, setStep, back, finish };
}
