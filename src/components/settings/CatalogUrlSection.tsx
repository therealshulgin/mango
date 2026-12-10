import React from "react";
import { Cloud } from "lucide-react";
import { t, type Lang } from "../../lib/i18n";
import type { MangoConfig } from "../../types/mango";

interface CatalogUrlSectionProps {
  lang: Lang;
  draft: MangoConfig;
  setDraft: React.Dispatch<React.SetStateAction<MangoConfig>>;
}

/** The URL of a public catalog.json, to receive new projects without updating Mango. */
export const CatalogUrlSection: React.FC<CatalogUrlSectionProps> = ({
  lang,
  draft,
  setDraft,
}) => (
  <section className="space-y-2">
    <h3 className="text-sm font-bold flex items-center gap-1.5">
      <Cloud className="w-4 h-4 text-[var(--info)]" />
      <span>{t(lang, "set.catalogUrlTitle")}</span>
    </h3>
    <p className="text-xs" style={{ color: "var(--text-muted)" }}>
      {t(lang, "set.catalogUrlDesc")}
    </p>
    <input
      value={draft.catalog_url}
      onChange={(e) =>
        setDraft({ ...draft, catalog_url: e.target.value })
      }
      placeholder={t(lang, "cat.remoteUrlPlaceholder")}
      className="w-full px-3.5 py-2 rounded-2xl text-xs font-mono outline-none"
      style={{
        background: "var(--bg-canvas)",
        border: "1px solid var(--border-subtle)",
      }}
    />
  </section>
);
