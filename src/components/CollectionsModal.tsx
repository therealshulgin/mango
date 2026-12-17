import React, { useRef, useState } from "react";
import { ArrowDown, ArrowUp, Check, FolderPlus, Layers, Pencil, Trash2, X } from "lucide-react";
import { useConfirm } from "../hooks/useConfirm";
import {
  COLLECTION_COLORS,
  createCollection,
  deleteCollection,
  moveCollection,
  renameCollection,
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

/** Switch-style Groups manager: create, edit, reorder, and remove custom game collections. */
export const CollectionsModal: React.FC<CollectionsModalProps> = ({
  lang,
  collections,
  libraryGameIds,
  onSave,
  onClose,
}) => {
  const panelRef = useRef<HTMLDivElement | null>(null);
  const [name, setName] = useState("");
  const [color, setColor] = useState<string>(COLLECTION_COLORS[0]);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState("");
  const [editColor, setEditColor] = useState<string>(COLLECTION_COLORS[0]);
  // A group goes on a second press: the bin of the next group takes the place of the one deleted
  const { armed, press } = useConfirm();

  useDialog(panelRef, {
    onBack: () => {
      if (!editingId) return false;
      sounds.back();
      setEditingId(null);
      return true;
    },
  });

  const handleCreate = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return;
    sounds.confirm();
    onSave(createCollection(collections, trimmed, color));
    setName("");
  };

  const startEdit = (col: GameCollection) => {
    sounds.tick();
    setEditingId(col.id);
    setEditName(col.name);
    setEditColor(sanitizeCollectionColor(col.color));
  };

  const commitEdit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!editingId || !editName.trim()) return;
    sounds.confirm();
    onSave(renameCollection(collections, editingId, editName, editColor));
    setEditingId(null);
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
              collections.map((col, idx) => {
                const count = libraryGameIds
                  ? col.game_ids.filter((id) => libraryGameIds.has(id)).length
                  : col.game_ids.length;
                const isEditing = editingId === col.id;
                return (
                <div
                  key={col.id}
                  data-collection-row={col.id}
                  className="px-3.5 py-2.5 rounded-2xl"
                  style={{
                    background: "var(--bg-canvas)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  {isEditing ? (
                    <form onSubmit={commitEdit} className="space-y-2">
                      <div className="flex items-center gap-1.5">
                        <input
                          type="text"
                          value={editName}
                          maxLength={40}
                          autoFocus
                          onChange={(e) => setEditName(e.target.value)}
                          className="flex-1 px-2.5 py-1.5 rounded-xl text-xs font-semibold outline-none"
                          style={{
                            background: "var(--bg-surface)",
                            border: "1px solid var(--border-strong)",
                            color: "var(--text-primary)",
                          }}
                        />
                        <button
                          type="submit"
                          disabled={!editName.trim()}
                          aria-label={t(lang, "col.saveEdit")}
                          title={t(lang, "col.saveEdit")}
                          className="p-1.5 rounded-lg text-white cursor-pointer disabled:opacity-40"
                          style={{ background: "var(--accent-solid)" }}
                        >
                          <Check className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            sounds.back();
                            setEditingId(null);
                          }}
                          aria-label={t(lang, "set.cancel")}
                          className="p-1.5 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer"
                        >
                          <X className="w-3.5 h-3.5" />
                        </button>
                      </div>
                      <div className="flex items-center gap-1.5">
                        {COLLECTION_COLORS.map((swatch) => (
                          <button
                            key={swatch}
                            type="button"
                            onClick={() => {
                              sounds.tick();
                              setEditColor(swatch);
                            }}
                            aria-label={swatch}
                            className="w-5 h-5 rounded-full cursor-pointer transition-transform hover:scale-110"
                            style={{
                              background: swatch,
                              boxShadow:
                                editColor === swatch
                                  ? "0 0 0 2px var(--bg-canvas), 0 0 0 3.5px var(--text-primary)"
                                  : undefined,
                            }}
                          />
                        ))}
                      </div>
                    </form>
                  ) : (
                    <div className="flex items-center justify-between gap-2">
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
                      <div className="flex items-center gap-0.5 shrink-0">
                        {collections.length > 1 && (
                          <>
                            <button
                              type="button"
                              disabled={idx === 0}
                              onClick={() => {
                                sounds.tick();
                                onSave(moveCollection(collections, col.id, -1));
                              }}
                              title={t(lang, "col.moveUp")}
                              aria-label={t(lang, "col.moveUp")}
                              className="p-1.5 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer disabled:opacity-30"
                            >
                              <ArrowUp className="w-3.5 h-3.5" />
                            </button>
                            <button
                              type="button"
                              disabled={idx === collections.length - 1}
                              onClick={() => {
                                sounds.tick();
                                onSave(moveCollection(collections, col.id, 1));
                              }}
                              title={t(lang, "col.moveDown")}
                              aria-label={t(lang, "col.moveDown")}
                              className="p-1.5 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer disabled:opacity-30"
                            >
                              <ArrowDown className="w-3.5 h-3.5" />
                            </button>
                          </>
                        )}
                        <button
                          type="button"
                          data-collection-edit={col.id}
                          onClick={() => startEdit(col)}
                          title={t(lang, "col.edit")}
                          aria-label={t(lang, "col.edit")}
                          className="p-1.5 rounded-lg hover:bg-[var(--hover-bg)] cursor-pointer"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          <Pencil className="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            press(col.id, () => {
                              sounds.back();
                              if (editingId === col.id) setEditingId(null);
                              onSave(deleteCollection(collections, col.id));
                            })
                          }
                          title={t(lang, "col.delete")}
                          aria-label={t(lang, "col.delete")}
                          className={`p-1.5 rounded-lg text-[10px] font-bold flex items-center gap-1 cursor-pointer ${
                            armed === col.id
                              ? "bg-red-600 text-white"
                              : "hover:bg-[var(--hover-bg)] text-[var(--danger)]"
                          }`}
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                          {armed === col.id && <span>{t(lang, "mods.deleteConfirm")}</span>}
                        </button>
                      </div>
                    </div>
                  )}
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
