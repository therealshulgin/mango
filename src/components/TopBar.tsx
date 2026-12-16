import React, { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import {
  BarChart3,
  Download,
  Gamepad2,
  Grid2x2,
  Images,
  LayoutList,
  Moon,
  Plus,
  RefreshCw,
  RotateCw,
  Search,
  Settings,
  Sparkles,
  Sun,
  Volume2,
  VolumeX,
  WifiOff,
} from "lucide-react";
import { t, type Lang } from "../lib/i18n";
import type { MangoUpdate } from "../types/mango";
import { Brand } from "./Brand";

export type MainTab = "library" | "catalog";

interface TopBarProps {
  lang: Lang;
  onToggleLang: () => void;
  activeTab: MainTab;
  onTabChange: (tab: MainTab) => void;
  activeGraphicsCount: number;
  search: string;
  onSearchChange: (q: string) => void;
  theme: string;
  onToggleTheme: () => void;
  soundsEnabled: boolean;
  onToggleSounds: () => void;
  viewMode: string;
  onToggleViewMode: () => void;
  scanning: boolean;
  onScan: () => void;
  onOpenUpdates: () => void;
  checkingUpdates: boolean;
  updateCount: number;
  onOpenAdd: () => void;
  onOpenAlbum: () => void;
  onOpenActivity: () => void;
  onOpenSettings: () => void;
  offlineMode?: boolean;
  padName: string | null;
  /** A newer Mango, found at start. */
  mangoUpdate: MangoUpdate | null;
  mangoUpdateBusy: boolean;
  onMangoUpdate: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  lang,
  onToggleLang,
  activeTab,
  onTabChange,
  activeGraphicsCount,
  search,
  onSearchChange,
  theme,
  onToggleTheme,
  soundsEnabled,
  onToggleSounds,
  viewMode,
  onToggleViewMode,
  scanning,
  onScan,
  onOpenUpdates,
  checkingUpdates,
  updateCount,
  onOpenAdd,
  onOpenAlbum,
  onOpenActivity,
  onOpenSettings,
  offlineMode = false,
  padName,
  mangoUpdate,
  mangoUpdateBusy,
  onMangoUpdate,
}) => {
  const formatClock = (l: Lang) =>
    new Date().toLocaleTimeString(l === "en" ? "en-US" : "fr-FR", {
      hour: "2-digit",
      minute: "2-digit",
    });

  const [clock, setClock] = useState(() => formatClock(lang));
  // The version comes from the build (tauri.conf.json), never typed here
  const [version, setVersion] = useState("");
  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);

  useEffect(() => {
    setClock(formatClock(lang));
    const id = setInterval(() => {
      setClock(formatClock(lang));
    }, 15000);
    return () => clearInterval(id);
  }, [lang]);

  return (
    <header
      data-nav-menu="page"
      className="flex items-center justify-between px-7 pt-5 pb-3 shrink-0 z-20 gap-3"
      style={{ borderBottom: "1px solid var(--border-subtle)" }}
    >
      {/* Left: Mango Brand + Clean Switch 2 Navigation Pills */}
      <div className="flex items-center gap-5 shrink-0">
        <Brand inBar subtitle={version ? `Recomp OS · v${version}` : "Recomp OS"} />

        <nav
          className="flex items-center p-1 rounded-full gap-1"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <button
            onClick={() => onTabChange("library")}
            className={`px-4 py-1.5 rounded-full text-sm font-semibold transition-all cursor-pointer ${
              activeTab === "library"
                ? "text-white shadow-sm"
                : "hover:opacity-90"
            }`}
            style={
              activeTab === "library"
                ? {
                    background:
                      "var(--accent-gradient)",
                  }
                : { color: "var(--text-secondary)" }
            }
          >
            {t(lang, "nav.library")}
          </button>

          <button
            onClick={() => onTabChange("catalog")}
            className={`px-4 py-1.5 rounded-full text-sm font-semibold transition-all flex items-center gap-1.5 cursor-pointer ${
              activeTab === "catalog"
                ? "text-white shadow-sm"
                : "hover:opacity-90"
            }`}
            style={
              activeTab === "catalog"
                ? {
                    background:
                      "var(--accent-gradient)",
                  }
                : { color: "var(--text-secondary)" }
            }
          >
            <Sparkles className="w-3.5 h-3.5" />
            {t(lang, "nav.catalog")}
          </button>
        </nav>
      </div>

      {/* Center: Compact Search, which gives way in a narrow window */}
      <div data-nav-skip="" className="relative w-64 min-w-0 hidden md:block">
        <Search
          className="w-4 h-4 absolute left-3.5 top-1/2 -translate-y-1/2 pointer-events-none"
          style={{ color: "var(--text-muted)" }}
        />
        <input
          type="text"
          value={search}
          onChange={(e) => onSearchChange(e.target.value)}
          placeholder={t(lang, "search.placeholder")}
          className="w-full pl-9 pr-3 py-1.5 rounded-full text-sm outline-none transition-all"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-primary)",
          }}
        />
      </div>

      {/* Right: Quick Tools + Status */}
      <div className="flex items-center gap-2 shrink-0">
        {activeTab === "library" && (
          <>
            <button
              onClick={onOpenUpdates}
              title={t(lang, "upd.title")}
              className="relative px-3 py-1.5 rounded-full text-xs font-semibold flex items-center gap-1.5 transition-all cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border:
                  updateCount > 0
                    ? "1px solid rgba(255, 84, 66, 0.45)"
                    : "1px solid var(--border-subtle)",
                color: "var(--text-primary)",
              }}
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${checkingUpdates ? "animate-spin" : ""}`}
              />
              <span>{t(lang, "topbar.updates")}</span>
              {updateCount > 0 && (
                <span className="ml-0.5 px-1.5 py-0.2 rounded-full text-[10px] font-bold text-white bg-[var(--danger-solid)]">
                  {updateCount}
                </span>
              )}
            </button>

            <button
              onClick={onScan}
              disabled={scanning}
              title={t(lang, "topbar.rescanTitle")}
              data-nav-label={t(lang, "topbar.rescanTitle")}
              className="relative p-2 rounded-full transition-all cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <RefreshCw
                className={`w-4 h-4 ${scanning ? "animate-spin" : ""}`}
              />
            </button>

            <button
              onClick={onToggleViewMode}
              title={
                viewMode === "carousel"
                  ? t(lang, "topbar.viewGridTitle")
                  : t(lang, "topbar.viewCarouselTitle")
              }
              data-nav-label={
                viewMode === "carousel"
                  ? t(lang, "topbar.viewGridTitle")
                  : t(lang, "topbar.viewCarouselTitle")
              }
              className="relative p-2 rounded-full transition-all cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              {viewMode === "carousel" ? (
                <Grid2x2 className="w-4 h-4" />
              ) : (
                <LayoutList className="w-4 h-4" />
              )}
            </button>

            <button
              onClick={onOpenAdd}
              title={t(lang, "topbar.addGameTitle")}
              data-nav-label={t(lang, "topbar.addGameTitle")}
              className="relative p-2 rounded-full transition-all cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <Plus className="w-4 h-4" />
            </button>

            <button
              onClick={onOpenAlbum}
              data-open-album="true"
              title={t(lang, "topbar.albumTitle")}
              data-nav-label={t(lang, "topbar.albumTitle")}
              className="relative p-2 rounded-full transition-all cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                color: "#38BDF8",
              }}
            >
              <Images className="w-4 h-4" />
            </button>

            <button
              onClick={onOpenActivity}
              data-open-activity="true"
              title={t(lang, "topbar.activityTitle")}
              data-nav-label={t(lang, "topbar.activityTitle")}
              className="relative p-2 rounded-full transition-all cursor-pointer hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <BarChart3 className="w-4 h-4" />
            </button>
          </>
        )}

        <button
          onClick={onToggleLang}
          title={t(lang, "topbar.langToggleTitle")}
          data-nav-label={t(lang, "topbar.langToggleTitle")}
          className="relative px-2.5 py-1.5 rounded-full text-[11px] font-extrabold tracking-wide transition-all cursor-pointer hover:brightness-110"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-primary)",
          }}
        >
          {lang.toUpperCase()}
        </button>

        <button
          onClick={onToggleSounds}
          title={
            soundsEnabled
              ? t(lang, "topbar.muteSounds")
              : t(lang, "topbar.enableSounds")
          }
          data-nav-label={
            soundsEnabled
              ? t(lang, "topbar.muteSounds")
              : t(lang, "topbar.enableSounds")
          }
          className="relative p-2 rounded-full transition-all cursor-pointer hover:brightness-110"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          {soundsEnabled ? (
            <Volume2 className="w-4 h-4" />
          ) : (
            <VolumeX className="w-4 h-4" />
          )}
        </button>

        <button
          onClick={onToggleTheme}
          title={
            theme === "dark"
              ? t(lang, "topbar.lightTheme")
              : t(lang, "topbar.darkTheme")
          }
          data-nav-label={
            theme === "dark"
              ? t(lang, "topbar.lightTheme")
              : t(lang, "topbar.darkTheme")
          }
          className="relative p-2 rounded-full transition-all cursor-pointer hover:brightness-110"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          {theme === "dark" ? (
            <Sun className="w-4 h-4" />
          ) : (
            <Moon className="w-4 h-4" />
          )}
        </button>

        <button
          onClick={onOpenSettings}
          title={t(lang, "topbar.settingsTitle")}
          data-nav-label={t(lang, "topbar.settingsTitle")}
          className="relative p-2 rounded-full transition-all cursor-pointer hover:brightness-110"
          style={{
            background: "var(--bg-surface)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          <Settings className="w-4 h-4" />
          {activeGraphicsCount > 0 && (
            <span
              className="absolute -top-0.5 -right-0.5 w-2.5 h-2.5 rounded-full bg-[#FF6B4A] border-2"
              style={{ borderColor: "var(--bg-canvas)" }}
            />
          )}
        </button>

        <div
          className="h-5 w-px mx-1"
          style={{ background: "var(--border-subtle)" }}
        />

        {mangoUpdate && (
          <button
            onClick={onMangoUpdate}
            disabled={mangoUpdateBusy}
            title={
              mangoUpdate.ready
                ? t(lang, "topbar.mangoRestartTitle", { version: mangoUpdate.version })
                : mangoUpdate.can_install
                  ? t(lang, "topbar.mangoUpdateTitle")
                  : t(lang, "topbar.mangoDownloadTitle")
            }
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-semibold transition-all cursor-pointer hover:brightness-110 disabled:cursor-default"
            style={{
              background: "rgba(255, 107, 74, 0.14)",
              color: "var(--accent-text)",
            }}
          >
            {mangoUpdateBusy ? (
              <RefreshCw className="w-3.5 h-3.5 animate-spin" />
            ) : mangoUpdate.ready ? (
              <RotateCw className="w-3.5 h-3.5" />
            ) : (
              <Download className="w-3.5 h-3.5" />
            )}
            <span>
              {mangoUpdate.ready
                ? t(lang, "topbar.mangoRestart")
                : t(lang, "topbar.mangoUpdate", { version: mangoUpdate.version })}
            </span>
          </button>
        )}

        {offlineMode && (
          <div
            data-topbar-offline="true"
            title={t(lang, "set.offlineModeDesc")}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-bold"
            style={{
              background: "rgba(245, 158, 11, 0.16)",
              color: "var(--warning)",
            }}
          >
            <WifiOff className="w-3.5 h-3.5" />
            <span className="hidden min-[1220px]:inline">{t(lang, "topbar.offline")}</span>
          </div>
        )}

        {padName && (
          <div
            title={padName}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-medium"
            style={{
              background: "rgba(45, 212, 191, 0.14)",
              color: "var(--teal)",
            }}
          >
            <Gamepad2 className="w-3.5 h-3.5" />
            <span className="hidden min-[1200px]:inline">{t(lang, "topbar.gamepad")}</span>
          </div>
        )}

        <span className="text-sm font-semibold tabular-nums tracking-tight ml-1">
          {clock}
        </span>
      </div>
    </header>
  );
};
