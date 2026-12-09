/**
 * Reads a dictionary entry only when the object holds it itself. Keys that come from a manifest
 * ("constructor", "toString", "__proto__"...) must never reach Object.prototype.
 */
export function own<T>(rec: Record<string, T> | null | undefined, key: string): T | undefined {
  return rec != null && Object.hasOwn(rec, key) ? rec[key] : undefined;
}
