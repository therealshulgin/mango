import { LINUX } from "./system";

/**
 * The window is drawn by WebKit on Linux, and not by Chromium. What it does otherwise is put right
 * in index.css under `[data-system="linux"]`, and here for images: it frames one that is not there
 * yet, with its text inside, and puts a question mark on one that failed. Out of sight until it is.
 */
export function prepareWebKit(): void {
  if (!LINUX) return;
  document.documentElement.dataset.system = "linux";
  // Drawn without the graphics card, as with NVIDIA's own driver: what moves all the time stays still
  if ("mangoPlain" in window) document.documentElement.dataset.plain = "";
  const mark = (there: boolean) => (e: Event) => {
    if (e.target instanceof HTMLImageElement) e.target.toggleAttribute("data-there", there);
  };
  document.addEventListener("load", mark(true), true);
  document.addEventListener("error", mark(false), true);
}
