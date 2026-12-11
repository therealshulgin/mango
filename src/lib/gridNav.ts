import { FOCUSABLE, moveFocus } from "./dialog";
import { follow } from "./follow";

/**
 * Moving on a page by lines and columns, with the controller or the arrow keys: one press goes
 * from one tile to the next, not through every button of a tile.
 *
 * Markers on the page:
 * - `data-nav-tile`: one stop for the whole tile, on its `data-nav-main` button (the tile itself,
 *   with `tabIndex={-1}`, while that button is disabled);
 * - `data-nav-key`: what the tile's details open;
 * - `data-nav-skip`: left out (a shortcut that repeats a control above);
 * - `data-nav-on`: set here on the stop the player is on, for its ring;
 * - `data-nav-menu`: the controls around the library's games, which move on their own: "page" for
 *   those of the whole page, "game" for those of the game the player is on.
 */
export type NavDirection = "left" | "right" | "up" | "down";

/** Where the player can stop: `el` takes the focus, `box` is measured and scrolled to. */
interface NavStop {
  el: HTMLElement;
  box: HTMLElement;
}

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

const centerX = (b: Box) => (b.left + b.right) / 2;

/** On one line: they share at least half the height of the shorter one. */
function sameLine(a: Box, b: Box): boolean {
  const shared = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
  return shared >= 0.5 * Math.min(a.bottom - a.top, b.bottom - b.top);
}

/** How far `x` is from a box, sideways: 0 over it. */
function sideDistance(b: Box, x: number): number {
  return x < b.left ? b.left - x : x > b.right ? x - b.right : 0;
}

/**
 * The stop a direction leads to from `current`, or -1 to stay there. Left and right keep to the
 * line; up and down go to the next line, to the stop closest to `goalX`: the column the player
 * keeps across shorter lines.
 */
export function neighbor(
  boxes: Box[],
  current: number,
  direction: NavDirection,
  goalX: number
): number {
  const from = boxes[current];
  const others = boxes.map((box, i) => ({ box, i })).filter(({ i }) => i !== current);
  if (direction === "left" || direction === "right") {
    const sign = direction === "right" ? 1 : -1;
    const ahead = others
      .filter(({ box }) => sameLine(box, from) && sign * (centerX(box) - centerX(from)) > 0)
      .sort((a, b) => sign * (centerX(a.box) - centerX(b.box)));
    return ahead[0]?.i ?? -1;
  }
  const down = direction === "down";
  const beyond = others.filter(
    ({ box }) =>
      !sameLine(box, from) &&
      (down
        ? box.top >= from.top && box.bottom > from.bottom
        : box.bottom <= from.bottom && box.top < from.top)
  );
  if (beyond.length === 0) return -1;
  const closest = beyond.reduce((a, b) =>
    (down ? b.box.top < a.box.top : b.box.bottom > a.box.bottom) ? b : a
  );
  return beyond
    .filter(({ box }) => sameLine(box, closest.box))
    .sort(
      (a, b) =>
        sideDistance(a.box, goalX) - sideDistance(b.box, goalX) ||
        Math.abs(centerX(a.box) - goalX) - Math.abs(centerX(b.box) - goalX)
    )[0].i;
}

// The stop the player is on, kept when its button stops taking the focus (disabled during an
// install), and the column they keep while moving up and down
let here: HTMLElement | null = null;
let goal: { box: HTMLElement; x: number } | null = null;
let marked: HTMLElement | null = null;
// The mouse was used last: no ring until the controller or the arrow keys move again
let byMouse = false;

function mark(box: HTMLElement | null) {
  if (marked && marked !== box) marked.removeAttribute("data-nav-on");
  box?.setAttribute("data-nav-on", "");
  marked = box;
}

// The ring follows the focus: gone when it goes elsewhere (the mouse, a window that opens), back
// when it returns to the player's stop (the window closed)
if (typeof document !== "undefined") {
  const holds = (box: HTMLElement | null, e: Event) =>
    box !== null && e.target instanceof Node && box.contains(e.target);
  document.addEventListener("focusin", (e) => {
    if (!byMouse && holds(here, e)) mark(here);
    else if (!holds(marked, e)) mark(null);
  });
  document.addEventListener("pointerdown", (e) => {
    byMouse = true;
    if (!holds(marked, e)) mark(null);
  });
}

function stopsOf(root: HTMLElement): NavStop[] {
  const stops: NavStop[] = [];
  const tiles = new Set<HTMLElement>();
  for (const el of root.querySelectorAll<HTMLElement>(`[data-nav-tile],${FOCUSABLE}`)) {
    if (el.getClientRects().length === 0 || el.closest("[data-nav-skip]")) continue;
    const tile = el.closest<HTMLElement>("[data-nav-tile]");
    if (!tile) {
      stops.push({ el, box: el });
    } else if (!tiles.has(tile)) {
      tiles.add(tile);
      const main = tile.querySelector<HTMLElement>("[data-nav-main]:not([disabled])");
      stops.push({ el: main ?? tile, box: tile });
    }
  }
  return stops;
}

/** The stop holding the focus, or the one the player was on while nothing holds it. */
function currentStop(stops: NavStop[]): number {
  const active = document.activeElement;
  if (active && active !== document.body) {
    const at = stops.findIndex((s) => s.box.contains(active));
    if (at >= 0) return at;
  }
  return here?.isConnected ? stops.findIndex((s) => s.box === here) : -1;
}

/** True when the mouse was used last: what has the focus was clicked, not reached by moving. */
export function usingMouse(): boolean {
  return byMouse;
}

/** Puts the player on a stop, `x` being the column they keep while moving up and down. */
function go({ el, box }: NavStop, x: number): void {
  byMouse = false;
  here = box;
  goal = { box, x };
  mark(box);
  el.focus({ preventScroll: true });
  follow(box);
}

/** The player leaves the controls for a list that shows its own choice, the library's games. */
export function leaveControls(): void {
  here = null;
  goal = null;
  mark(null);
  const active = document.activeElement;
  if (active instanceof HTMLElement) active.blur();
}

/**
 * Moves the player among the controls of `roots`, around a list that moves on its own (the
 * library's games): `list` stands for all of it, at the tile chosen there. "list" when the move
 * leads back to it, false when there is nowhere to go. With nothing chosen anywhere, the first
 * press goes to the control closest to the middle of the screen.
 */
export function moveAround(
  roots: HTMLElement[],
  direction: NavDirection,
  list: HTMLElement | null,
  fromList: boolean
): boolean | "list" {
  const stops = roots.flatMap(stopsOf);
  const inList = list ? stops.push({ el: list, box: list }) - 1 : -1;
  if (stops.length === 0) return false;
  const boxes: Box[] = stops.map((s) => s.box.getBoundingClientRect());
  const at = fromList ? inList : currentStop(stops);
  let to: number;
  let x: number;
  if (at < 0) {
    const away = (b: Box) =>
      Math.hypot(centerX(b) - innerWidth / 2, (b.top + b.bottom) / 2 - innerHeight / 2);
    to = boxes.reduce((best, b, i) => (i !== inList && away(b) < away(boxes[best]) ? i : best), 0);
    if (to === inList) return false;
    x = centerX(boxes[to]);
  } else {
    x = goal?.box === stops[at].box ? goal.x : centerX(boxes[at]);
    to = neighbor(boxes, at, direction, x);
    if (to < 0) return false;
    if (direction === "left" || direction === "right") x = centerX(boxes[to]);
  }
  if (to === inList) {
    leaveControls();
    return "list";
  }
  go(stops[to], x);
  return true;
}

/** Moves the player from `from`, outside `roots`, to their closest stop in that direction. */
export function enterGrid(roots: HTMLElement[], from: Element, direction: NavDirection): boolean {
  const stops = roots.flatMap(stopsOf);
  const start = from.getBoundingClientRect();
  const boxes: Box[] = [...stops.map((s) => s.box.getBoundingClientRect()), start];
  const x = centerX(start);
  const to = neighbor(boxes, boxes.length - 1, direction, x);
  if (to < 0) return false;
  go(stops[to], x);
  return true;
}

/**
 * Moves the player inside `root` one line or one column over; false when there is nowhere to go.
 * The first press on a page goes to the first tile in view.
 */
export function moveInGrid(root: HTMLElement, direction: NavDirection): boolean {
  const stops = stopsOf(root);
  if (stops.length === 0) return false;
  const boxes: Box[] = stops.map((s) => s.box.getBoundingClientRect());
  const at = currentStop(stops);

  let to: number;
  let x: number;
  if (at < 0) {
    const view = root.getBoundingClientRect();
    const inView = (b: Box) => b.bottom > view.top + 80 && b.top < view.bottom - 80;
    to = stops.findIndex((s, i) => s.box.hasAttribute("data-nav-tile") && inView(boxes[i]));
    if (to < 0) to = 0;
    x = centerX(boxes[to]);
  } else {
    x = goal?.box === stops[at].box ? goal.x : centerX(boxes[at]);
    to = neighbor(boxes, at, direction, x);
    if (to < 0) return false;
    if (direction === "left" || direction === "right") x = centerX(boxes[to]);
  }

  go(stops[to], x);
  return true;
}

/**
 * Moves the player to the previous or next control of a window, with the ring: the browser shows
 * none of its own there once the mouse was used.
 */
export function moveInWindow(root: HTMLElement, delta: number): boolean {
  if (!moveFocus(root, delta)) return false;
  byMouse = false;
  mark(document.activeElement as HTMLElement);
  return true;
}

/** Puts the player on `el` when a page opens, with its ring unless the mouse is in use. */
export function startOn(el: HTMLElement): void {
  here = el;
  goal = null;
  el.focus({ preventScroll: true });
  if (!byMouse) mark(el);
}

/** The `data-nav-key` of the tile the player is on, if any. */
export function focusedTileKey(root: HTMLElement): string | null {
  const active = document.activeElement;
  const tile =
    (active instanceof HTMLElement && root.contains(active)
      ? active.closest<HTMLElement>("[data-nav-tile]")
      : null) ?? (marked && root.contains(marked) ? marked : null);
  return tile?.getAttribute("data-nav-key") ?? null;
}
