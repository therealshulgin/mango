import React, { useRef, useState } from "react";
import { FolderPlus, Layers, Trash2, X } from "lucide-react";
import {
  COLLECTION_COLORS,
  createCollection,
  deleteCollection,
  sanitizeCollectionColor,
} from "../lib/collections";
import { closeOnBackdrop, useDialog } from "../lib/dialog";
import { t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type { GameCollection } from "../types/mango";

interface CollectionsModalProps {
  lang: Lang;
  collections: GameCollection[];
  libraryGameIds?: Set<string>;
  onSave: (next: GameCollection[]) => void;
  onClose: () => void;
}

/** Switch-style Groups manager: create and remove custom game collections cleanly with keyboard or pad. */
export const CollectionsModal: React.FC<CollectionsModalProps> = ({
  lang,
  collections,
  libraryGameIds,
  onSave,
  onClose,
}) => {
  const panelRef = useRef<HTMLDivElement | null>(null);
  useDialog(panelRef);
  const [name, setName] = useState("");
  const [color, setColor] = useState<string>(COLLECTION_COLORS[0]);

  const handleCreate = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return;
    sounds.confirm();
    onSave(createCollection(collections, trimmed, color));
    setName("");
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm p-4"
      {...closeOnBackdrop(onClose)}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="collections-modal-title"
        data-collections-modal="true"
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[480px] rounded-[28px] overflow-hidden shadow-2xl animate-fade-up"
        style={{
          background: "var(--bg-surface)",
          border: "1px solid var(--border-strong)",
        }}
      >
        <div
          className="px-6 py-4 flex items-center justify-between gap-3"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-2.5">
            <Layers className="w-5 h-5 text-[var(--accent-text)]" />
            <h2 id="collections-modal-title" className="text-base font-extrabold">
              {t(lang, "col.title")}
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={t(lang, "common.close")}
            className="p-2 rounded-full hover:bg-[var(--hover-bg)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-6 space-y-5">
          <form onSubmit={handleCreate} className="space-y-3">
            <div className="flex gap-2">
              <input
                type="text"
                value={name}
                maxLength={40}
                onChange={(e) => setName(e.target.value)}
                placeholder={t(lang, "col.placeholder")}
                className="flex-1 px-3.5 py-2 rounded-xl text-xs font-semibold outline-none"
                style={{
                  background: "var(--bg-canvas)",
                  border: "1px solid var(--border-strong)",
                  color: "var(--text-primary)",
                }}
              />
              <button
                type="submit"
                disabled={!name.trim()}
                data-collections-create="true"
                className="px-3.5 py-2 rounded-xl text-xs font-bold text-white flex items-center gap-1.5 cursor-pointer disabled:opacity-40"
                style={{ background: "var(--accent-gradient)" }}
              >
                <FolderPlus className="w-3.5 h-3.5" />
                <span>{t(lang, "col.create")}</span>
              </button>
            </div>
            <div className="flex items-center gap-2">
              {COLLECTION_COLORS.map((swatch) => (
                <button
                  key={swatch}
                  type="button"
                  onClick={() => {
                    sounds.tick();
                    setColor(swatch);
                  }}
                  aria-label={swatch}
                  className="w-6 h-6 rounded-full cursor-pointer transition-transform hover:scale-110"
                  style={{
                    background: swatch,
                    boxShadow:
                      color === swatch
                        ? "0 0 0 2px var(--bg-surface), 0 0 0 4px var(--text-primary)"
                        : undefined,
                  }}
                />
              ))}
            </div>
          </form>

          <div className="space-y-2 max-h-60 overflow-y-auto">
            {collections.length === 0 ? (
              <p className="text-xs text-center py-4" style={{ color: "var(--text-muted)" }}>
                {t(lang, "col.empty")}
              </p>
            ) : (
              collections.map((col) => {
                const count = libraryGameIds
                  ? col.game_ids.filter((id) => libraryGameIds.has(id)).length
                  : col.game_ids.length;
                return (
                <div
                  key={col.id}
                  className="flex items-center justify-between gap-3 px-3.5 py-2.5 rounded-2xl"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <div className="flex items-center gap-2.5 min-w-0">
                    <span
                      className="w-3 h-3 rounded-full shrink-0"
                      style={{ background: sanitizeCollectionColor(col.color) }}
                    />
                    <span className="text-xs font-bold truncate">{col.name}</span>
                    <span
                      className="text-[11px] tabular-nums shrink-0"
                      style={{ color: "var(--text-muted)" }}
                    >
                      ({count})
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      sounds.back();
                      onSave(deleteCollection(collections, col.id));
                    }}
                    title={t(lang, "col.delete")}
                    aria-label={t(lang, "col.delete")}
                    className="p-1.5 rounded-lg hover:bg-[var(--hover-bg)] text-[var(--danger)] cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
                );
              })
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
