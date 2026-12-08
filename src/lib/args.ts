/** Splits a launch argument string, keeping double-quoted parts together. */
export function parseArgs(input: string): string[] {
  const out: string[] = [];
  let current = "";
  let inQuotes = false;
  let hasToken = false;
  for (const ch of input) {
    if (ch === '"') {
      inQuotes = !inQuotes;
      hasToken = true;
      continue;
    }
    if (!inQuotes && /\s/.test(ch)) {
      if (hasToken) {
        out.push(current);
        current = "";
        hasToken = false;
      }
      continue;
    }
    current += ch;
    hasToken = true;
  }
  if (hasToken) out.push(current);
  return out;
}

/** Inverse of parseArgs: quotes arguments that contain whitespace. */
export function formatArgs(args: string[]): string {
  return args
    .map((a) => (a === "" || /\s/.test(a) ? `"${a.replace(/"/g, "")}"` : a))
    .join(" ");
}
