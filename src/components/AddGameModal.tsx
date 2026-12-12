import React, { useRef, useState } from "react";
import { FolderOpen, PlusCircle, X } from "lucide-react";
import { api } from "../lib/api";
import { parseArgs } from "../lib/args";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { t, type Lang } from "../lib/i18n";
import { PLATFORMS } from "../lib/platforms";
import { sounds } from "../lib/sounds";
import { LINUX, PROGRAM_EXTENSIONS, exampleFolder } from "../lib/system";
import type { AddManualGameRequest } from "../types/mango";

interface AddGameModalProps {
  lang: Lang;
  onClose: () => void;
  /** Adds the game; false when it was refused. */
  onAdd: (req: AddManualGameRequest) => Promise<boolean>;
}

export const AddGameModal: React.FC<AddGameModalProps> = ({
  lang,
  onClose,
  onAdd,
}) => {
  const dialogRef = useRef<HTMLFormElement | null>(null);
  useDialog(dialogRef);
  const [name, setName] = useState("");
  // "": the console Mango finds (manifest, catalog, names), kept unless one is picked
  const [platform, setPlatform] = useState("");
  const [installDir, setInstallDir] = useState("");
  const [exePath, setExePath] = useState("");
  const [args, setArgs] = useState("");
  const [repo, setRepo] = useState("");
  const [adding, setAdding] = useState(false);

  const handlePickFolder = async () => {
    const dir = await api.pickFolder(t(lang, "add.pickFolderTitle"));
    if (!dir) return;
    setInstallDir(dir);
    if (!name) {
      const base = dir.split(/[\\/]/).filter(Boolean).pop() || "";
      setName(base);
    }
  };

  const handlePickExe = async () => {
    const file = await api.pickFile(t(lang, "add.pickExeTitle"), PROGRAM_EXTENSIONS);
    if (!file) return;
    setExePath(file);
    if (!installDir) {
      setInstallDir(file.replace(/[\\/][^\\/]*$/, ""));
    }
    if (file.toLowerCase().includes("longshot") && !args) {
      setArgs("--play");
      if (!repo) {
        setRepo("forgejo:git.magicbean.dev/MagicBeanDev/LongshotLauncher");
      }
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (adding || (!installDir.trim() && !exePath.trim())) return;
    sounds.confirm();
    setAdding(true);
    const added = await onAdd({
      name: name.trim() || t(lang, "add.defaultName"),
      platform,
      install_dir: installDir.trim(),
      exe_path: exePath.trim(),
      launch_args: parseArgs(args),
      repo: repo.trim() || null,
      ini_path: null,
      accent_color: null,
    });
    setAdding(false);
    // Refused (no program there, a repository misspelt): the window stays, to correct it
    if (added) onClose();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-6 bg-black/65 backdrop-blur-sm"
      {...closeOnBackdrop(onClose)}
    >
      <form
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="add-game-modal-title"
        tabIndex={-1}
        onSubmit={handleSubmit}
        className="w-full max-w-lg rounded-3xl overflow-hidden animate-modal shadow-2xl"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="px-6 py-4 flex items-center justify-between"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-2 font-extrabold text-base">
            <PlusCircle className="w-5 h-5 text-[var(--accent-text)]" />
            <span id="add-game-modal-title">{t(lang, "add.title")}</span>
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

        <div className="p-6 space-y-4">
          <div className="space-y-1.5">
            <label className="text-xs font-semibold">
              {t(lang, "add.folderLabel")}
            </label>
            <div className="flex gap-2">
              <input
                value={installDir}
                onChange={(e) => setInstallDir(e.target.value)}
                placeholder={exampleFolder("Games/Recomps/MyGame")}
                className="flex-1 px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              />
              <button
                type="button"
                onClick={handlePickFolder}
                className="px-3.5 py-2 rounded-xl text-xs font-bold flex items-center gap-1.5 cursor-pointer"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-strong)",
                }}
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>{t(lang, "add.folderBtn")}</span>
              </button>
            </div>
          </div>

          <div className="space-y-1.5">
            <label className="text-xs font-semibold">
              {t(lang, "add.exeLabel")}
            </label>
            <div className="flex gap-2">
              <input
                value={exePath}
                onChange={(e) => setExePath(e.target.value)}
                placeholder={LINUX ? "~/.../LongshotLauncher.AppImage" : "C:\\...\\LongshotLauncher.exe"}
                className="flex-1 px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              />
              <button
                type="button"
                onClick={handlePickExe}
                className="px-3.5 py-2 rounded-xl text-xs font-bold cursor-pointer"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-strong)",
                }}
              >
                {t(lang, "add.exeBtn")}
              </button>
            </div>
          </div>

          <div className="grid grid-cols-3 gap-3">
            <div className="col-span-2 space-y-1.5">
              <label className="text-xs font-semibold">
                {t(lang, "add.gameName")}
              </label>
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="The Legend of Zelda: Ocarina of Time"
                className="w-full px-3.5 py-2 rounded-xl text-sm outline-none"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              />
            </div>
            <div className="space-y-1.5">
              <label className="text-xs font-semibold">
                {t(lang, "add.platform")}
              </label>
              <select
                value={platform}
                onChange={(e) => setPlatform(e.target.value)}
                className="w-full px-3 py-2 rounded-xl text-sm outline-none cursor-pointer"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <option value="">{t(lang, "add.platformAuto")}</option>
                {PLATFORMS.map((p) => (
                  <option key={p} value={p}>
                    {p}
                  </option>
                ))}
                <option value="PC">PC</option>
              </select>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1.5">
              <label className="text-xs font-semibold">
                {t(lang, "add.args")}
              </label>
              <input
                value={args}
                onChange={(e) => setArgs(e.target.value)}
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
                {t(lang, "add.repo")}
              </label>
              <input
                value={repo}
                onChange={(e) => setRepo(e.target.value)}
                placeholder="owner/repo"
                className="w-full px-3.5 py-2 rounded-xl text-xs font-mono outline-none"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-subtle)",
                }}
              />
            </div>
          </div>
        </div>

        <div
          className="px-6 py-4 flex justify-end gap-2"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-2xl text-xs font-bold cursor-pointer"
            style={{
              background: "var(--bg-canvas)",
              color: "var(--text-secondary)",
            }}
          >
            {t(lang, "add.cancel")}
          </button>
          <button
            type="submit"
            disabled={adding || (!installDir.trim() && !exePath.trim())}
            className="px-5 py-2 rounded-2xl text-xs font-bold text-white cursor-pointer disabled:opacity-40"
            style={{
              background:
                "var(--accent-gradient)",
            }}
          >
            {t(lang, "add.submit")}
          </button>
        </div>
      </form>
    </div>
  );
};
