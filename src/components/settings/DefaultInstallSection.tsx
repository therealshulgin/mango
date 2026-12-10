import React from "react";
import { t, type Lang } from "../../lib/i18n";
import type { MangoConfig } from "../../types/mango";

interface DefaultInstallSectionProps {
  lang: Lang;
  draft: MangoConfig;
  setDraft: React.Dispatch<React.SetStateAction<MangoConfig>>;
  onPickDefaultInstall: () => void;
}

/** The folder where new recomps from the catalog are installed. */
export const DefaultInstallSection: React.FC<DefaultInstallSectionProps> = ({
  lang,
  draft,
  setDraft,
  onPickDefaultInstall: handlePickDefaultInstall,
}) => (
  <section className="space-y-2">
    <h3 className="text-sm font-bold">
      {t(lang, "set.defaultInstallTitle")}
    </h3>
    <p className="text-xs" style={{ color: "var(--text-muted)" }}>
      {t(lang, "set.defaultInstallDesc")}
    </p>
    <div className="flex gap-2">
      <input
        value={draft.default_install_dir}
        onChange={(e) =>
          setDraft({ ...draft, default_install_dir: e.target.value })
        }
        className="flex-1 px-3.5 py-2 rounded-2xl text-xs font-mono outline-none"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-subtle)",
        }}
      />
      <button
        onClick={handlePickDefaultInstall}
        className="px-4 py-2 rounded-2xl text-xs font-bold cursor-pointer"
        style={{
          background: "var(--bg-canvas)",
          border: "1px solid var(--border-strong)",
        }}
      >
        {t(lang, "set.browse")}
      </button>
    </div>
  </section>
);
