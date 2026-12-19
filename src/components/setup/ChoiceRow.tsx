import React from "react";
import { Check } from "lucide-react";

interface ChoiceRowProps {
  title: string;
  detail: string;
  /** Said at the end of the line: an emulation still young. */
  badge?: React.ReactNode;
  on: boolean;
  onToggle: () => void;
}

/** One line of a setup screen, kept or not: a folder, the emulated games. */
export const ChoiceRow: React.FC<ChoiceRowProps> = ({ title, detail, badge, on, onToggle }) => (
  <button
    type="button"
    role="checkbox"
    aria-checked={on}
    onClick={onToggle}
    className="w-full text-left rounded-2xl px-4 py-3 flex items-center gap-3.5 cursor-pointer transition-all hover:brightness-105"
    style={{
      background: "var(--bg-surface)",
      border: on ? "1px solid rgba(255, 107, 74, 0.45)" : "1px solid var(--border-subtle)",
    }}
  >
    <span
      className="w-5 h-5 rounded-md flex items-center justify-center shrink-0 transition-colors"
      style={
        on
          ? { background: "var(--accent-gradient)", color: "#fff" }
          : { background: "var(--bg-canvas)", border: "1px solid var(--border-strong)" }
      }
    >
      {on && <Check className="w-3.5 h-3.5" />}
    </span>
    <span className="min-w-0 flex-1">
      <span className="block text-sm font-semibold truncate" title={title}>
        {title}
      </span>
      <span
        className="block text-xs mt-0.5 truncate"
        style={{ color: "var(--text-secondary)" }}
        title={detail}
      >
        {detail}
      </span>
    </span>
    {badge}
  </button>
);
