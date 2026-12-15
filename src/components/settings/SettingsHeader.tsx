import React from "react";
import { Gamepad2, Settings, SlidersHorizontal, X } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import { sounds } from "../../lib/sounds";
import { LINUX } from "../../lib/system";
import { type SettingsTab } from "../SettingsModal";

interface SettingsHeaderProps {
  lang: Lang;
  activeTab: SettingsTab;
  setActiveTab: React.Dispatch<React.SetStateAction<SettingsTab>>;
  activeGfxCount: number;
  onClose: () => void;
}

/** The settings window's title, its General / Graphics switch and its close button. */
export const SettingsHeader: React.FC<SettingsHeaderProps> = ({
  lang,
  activeTab,
  setActiveTab,
  activeGfxCount,
  onClose,
}) => (
  <div
    className="px-6 py-4 flex flex-wrap items-center justify-between gap-3 shrink-0"
    style={{ borderBottom: "1px solid var(--border-subtle)" }}
  >
    <div className="flex items-center gap-4">
      <h2 id="settings-modal-title" className="text-lg font-extrabold">
        {t(lang, "set.title")}
      </h2>
      <div
        className="flex p-1 rounded-full gap-1"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        <button
          type="button"
          onClick={() => {
            sounds.tick();
            setActiveTab("general");
          }}
          className="px-3.5 py-1 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all"
          style={
            activeTab === "general"
              ? {
                  background:
                    "var(--accent-gradient)",
                  color: "#fff",
                }
              : { color: "var(--text-secondary)" }
          }
        >
          <Settings className="w-3.5 h-3.5" />
          <span>{t(lang, "set.tabGeneral")}</span>
        </button>
        <button
          type="button"
          onClick={() => {
            sounds.tick();
            setActiveTab("graphics");
          }}
          className="px-3.5 py-1 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all"
          style={
            activeTab === "graphics"
              ? {
                  background:
                    "var(--accent-gradient)",
                  color: "#fff",
                }
              : { color: "var(--text-secondary)" }
          }
        >
          <SlidersHorizontal className="w-3.5 h-3.5" />
          <span>{t(lang, LINUX ? "set.tabGraphicsOnly" : "set.tabGraphics")}</span>
          {activeGfxCount > 0 && (
            <span
              className="px-1.5 py-0.2 rounded-full text-[10px] font-bold"
              style={
                activeTab === "graphics"
                  ? { background: "rgba(255,255,255,0.25)", color: "#fff" }
                  : { background: "rgba(255,107,74,0.2)", color: "var(--accent-text)" }
              }
            >
              {activeGfxCount}
            </span>
          )}
        </button>
        <button
          type="button"
          onClick={() => {
            sounds.tick();
            setActiveTab("emulators");
          }}
          className="px-3.5 py-1 rounded-full text-xs font-bold flex items-center gap-1.5 cursor-pointer transition-all"
          style={
            activeTab === "emulators"
              ? {
                  background: "var(--accent-gradient)",
                  color: "#fff",
                }
              : { color: "var(--text-secondary)" }
          }
        >
          <Gamepad2 className="w-3.5 h-3.5" />
          <span>{t(lang, "set.tabEmulators")}</span>
        </button>
      </div>
    </div>

    <button
      type="button"
      onClick={onClose}
      title={t(lang, "common.close")}
      aria-label={t(lang, "common.close")}
      className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
    >
      <X className="w-4 h-4" />
    </button>
  </div>
);
