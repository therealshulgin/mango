/**
 * Brings the player's tile into view, smoothly, and keeps up when it changes again before the
 * page is there. A direction held down goes through nine tiles a second: the browser's own smooth
 * scrolling starts over at each one, and left the tile several screens behind.
 */

/** How fast the page catches up: the time to cover two thirds of the way, in milliseconds. */
const ONE_PRESS = 75;
const HELD_DOWN = 40;
/** Calls closer together than this come from a direction held down. */
const REPEAT = 250;

/** A page on its way: where it goes, and where it is, between two pixels included. */
interface Course {
  left: number;
  top: number;
  x: number;
  y: number;
  pace: number;
  drawn: number;
}

const courses = new Map<HTMLElement, Course>();
/** The last tile followed on each page: where it is, and when. */
const lastTiles = new WeakMap<HTMLElement, { top: number; at: number }>();

/** When the mouse was last pressed. */
let pressed = -Infinity;
const CLICK = 1000;

if (typeof window !== "undefined") {
  const options = { capture: true, passive: true };
  // The player takes the wheel or the scroll bar: the page is theirs
  window.addEventListener("wheel", () => courses.clear(), options);
  window.addEventListener(
    "pointerdown",
    () => {
      courses.clear();
      pressed = performance.now();
    },
    options
  );
}

/** The closest element around `box` that scrolls. */
function scrollerOf(box: HTMLElement): HTMLElement | null {
  for (let el = box.parentElement; el; el = el.parentElement) {
    const { overflowX, overflowY } = getComputedStyle(el);
    if (/auto|scroll/.test(overflowY) && el.scrollHeight > el.clientHeight) return el;
    if (/auto|scroll/.test(overflowX) && el.scrollWidth > el.clientWidth) return el;
  }
  return null;
}

/**
 * Where to scroll, from `at`, to show `start` to `end` in a view of `size` pixels: no further than
 * needed, and `ahead` more on the side the player is going to. The tile itself comes first.
 */
export function aim(
  start: number,
  end: number,
  at: number,
  size: number,
  ahead: number
): number {
  let to = at;
  const further = [start + Math.min(ahead, 0), end + Math.max(ahead, 0)];
  for (const [low, high] of [further, [start, end]]) {
    if (high > to + size) to = high - size;
    if (low < to) to = low;
  }
  return to;
}

function draw(scroller: HTMLElement, now: number) {
  const course = courses.get(scroller);
  if (!course) return;
  // A frame's own time may come a little before the call that started the course
  const elapsed = Math.min(Math.max(now - course.drawn, 0), 50);
  const step = 1 - Math.exp(-elapsed / course.pace);
  course.drawn = now;
  course.x += (course.left - course.x) * step;
  course.y += (course.top - course.y) * step;
  const there =
    Math.abs(course.left - course.x) < 0.5 && Math.abs(course.top - course.y) < 0.5;
  scroller.scrollLeft = there ? course.left : course.x;
  scroller.scrollTop = there ? course.top : course.y;
  if (there) courses.delete(scroller);
  else requestAnimationFrame((next) => draw(scroller, next));
}

/**
 * Scrolls until `box` is in view, its `scroll-margin` included unless it was clicked: the page must
 * not slip away under the next click. `centered` keeps it in the middle of the line instead (the
 * carousel).
 */
export function follow(box: HTMLElement, centered = false): void {
  const scroller = scrollerOf(box);
  if (!scroller) return;
  const now = performance.now();
  const view = scroller.getBoundingClientRect();
  const rect = box.getBoundingClientRect();
  const margin = getComputedStyle(box);
  const room = now - pressed < CLICK ? 0 : 1;
  // Places on the page itself, whatever part of it shows
  const left = rect.left - view.left + scroller.scrollLeft;
  const top = rect.top - view.top + scroller.scrollTop;
  const width = scroller.clientWidth;
  const height = scroller.clientHeight;

  const last = lastTiles.get(scroller);
  const held = last !== undefined && now - last.at < REPEAT;
  lastTiles.set(scroller, { top, at: now });

  const under = courses.get(scroller);
  const x = centered
    ? left + rect.width / 2 - width / 2
    : aim(left, left + rect.width, under?.left ?? scroller.scrollLeft, width, 0);
  const y = aim(
    top - room * parseFloat(margin.scrollMarginTop),
    top + rect.height + room * parseFloat(margin.scrollMarginBottom),
    under?.top ?? scroller.scrollTop,
    height,
    // One line ahead: the tile stays clear of the edge while the page runs after it
    held ? top - last.top : 0
  );
  const within = (to: number, most: number) => Math.max(0, Math.min(most, to));
  courses.set(scroller, {
    left: within(x, scroller.scrollWidth - width),
    top: within(y, scroller.scrollHeight - height),
    x: under?.x ?? scroller.scrollLeft,
    y: under?.y ?? scroller.scrollTop,
    pace: held ? HELD_DOWN : ONE_PRESS,
    drawn: under?.drawn ?? now,
  });
  if (!under) requestAnimationFrame((next) => draw(scroller, next));
}
