/** A text as a search reads it, without Latin accents or case: "pokemon" finds "Pokémon". */
export const fold = (text: string): string =>
  text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();

/** What an id keeps of a name: its Latin letters and digits, "-" between its words. */
export const slug = (name: string): string =>
  fold(name)
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
