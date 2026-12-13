import React, { useRef } from "react";
import { Download } from "lucide-react";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { t, type Lang } from "../lib/i18n";

interface RuntimeModalProps {
  lang: Lang;
  /** The emulator that needs it: "Dolphin". */
  engine: string;
  onInstall: () => void;
  onClose: () => void;
}

/** Offers Microsoft's Visual C++ runtime, which an emulator needs and this PC does not have. */
export const RuntimeModal: React.FC<RuntimeModalProps> = ({ lang, engine, onInstall, onClose }) => {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  useDialog(dialogRef);
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-6 bg-black/65 backdrop-blur-sm"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="runtime-modal-title"
        tabIndex={-1}
        className="w-full max-w-md rounded-3xl overflow-hidden animate-modal shadow-2xl p-6 space-y-4"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="space-y-1">
          <h2 id="runtime-modal-title" className="text-base font-extrabold">
            Microsoft Visual C++
          </h2>
          <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
            {t(lang, "runtime.needed", { engine })}
          </p>
        </div>
        <div className="flex items-center justify-end gap-2.5">
          <button
            type="button"
            onClick={onClose}
            className="px-5 py-2.5 rounded-2xl text-sm font-bold cursor-pointer hover:brightness-110"
            style={{
              background: "var(--bg-canvas)",
              border: "1px solid var(--border-strong)",
            }}
          >
            {t(lang, "set.cancel")}
          </button>
          <button
            type="button"
            onClick={onInstall}
            className="px-5 py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer hover:brightness-110 flex items-center gap-2"
            style={{ background: "var(--accent-gradient)" }}
          >
            <Download className="w-4 h-4" />
            <span>{t(lang, "runtime.install")}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
