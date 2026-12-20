/**
 * Splits a launch argument string, keeping double-quoted parts together. Inside one, two quotes are one
 * of the argument's own: a path that ends with "\\" closes its quotes as it should.
 */
export function parseArgs(input: string): string[] {
  const out: string[] = [];
  let current = "";
  let inQuotes = false;
  let hasToken = false;
  for (let i = 0; i < input.length; i++) {
    const ch = input[i];
    if (ch === '"') {
      if (inQuotes && input[i + 1] === '"') {
        current += ch;
        i++;
      } else {
        inQuotes = !inQuotes;
      }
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

/** Inverse of parseArgs: quotes the arguments with whitespace or a quote of their own. */
export function formatArgs(args: string[]): string {
  return args
    .map((a) => (a === "" || /[\s"]/.test(a) ? `"${a.replace(/"/g, '""')}"` : a))
    .join(" ");
}
