/**
 * Mango on Linux: no DLL to deploy, no SNES engine, disks known by the folder they are mounted on,
 * programs without an extension.
 */
export const LINUX =
  typeof navigator !== "undefined" && /linux/i.test(navigator.userAgent ?? "");

/** A folder as this system writes one, for the examples. */
export const exampleFolder = (name: string): string => (LINUX ? `~/${name}` : `D:\\${name.replace(/\//g, "\\")}`);

/** The files a program may be, for a file picker: any, where its name does not tell. */
export const PROGRAM_EXTENSIONS: string[] = LINUX ? [] : ["exe"];
