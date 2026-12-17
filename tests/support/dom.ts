/**
 * Just enough of a browser for react-dom to draw Mango's windows under Node, without jsdom: nodes,
 * attributes, the selectors the code uses, events with their capture and bubble phases, and the
 * focus as Chromium moves it (an element that leaves the page gives it back to the body, without
 * an event). Nothing is laid out: every element on the page has one empty box.
 *
 * Imported first by a test, before React and the code under test read `window` and `document`.
 */
/* eslint-disable @typescript-eslint/no-explicit-any */

const HTML_NS = "http://www.w3.org/1999/xhtml";
const FORM_CONTROLS = ["button", "input", "select", "textarea"];

export class FakeEvent {
  type: string;
  bubbles: boolean;
  cancelable: boolean;
  defaultPrevented = false;
  target: any = null;
  currentTarget: any = null;
  eventPhase = 0;
  timeStamp = Date.now();
  isTrusted = true;
  stopped = false;
  stoppedNow = false;
  [extra: string]: unknown;

  constructor(type: string, init: Record<string, unknown> = {}) {
    this.type = type;
    this.bubbles = Boolean(init.bubbles);
    this.cancelable = Boolean(init.cancelable);
    Object.assign(this, init);
  }
  preventDefault() {
    if (this.cancelable) this.defaultPrevented = true;
  }
  stopPropagation() {
    this.stopped = true;
  }
  stopImmediatePropagation() {
    this.stopped = true;
    this.stoppedNow = true;
  }
}

interface Listener {
  type: string;
  fn: any;
  capture: boolean;
}

class FakeTarget {
  listeners: Listener[] = [];
  addEventListener(type: string, fn: any, opts?: boolean | { capture?: boolean }) {
    const capture = typeof opts === "boolean" ? opts : Boolean(opts?.capture);
    if (this.listeners.some((l) => l.type === type && l.fn === fn && l.capture === capture)) return;
    this.listeners.push({ type, fn, capture });
  }
  removeEventListener(type: string, fn: any, opts?: boolean | { capture?: boolean }) {
    const capture = typeof opts === "boolean" ? opts : Boolean(opts?.capture);
    this.listeners = this.listeners.filter(
      (l) => !(l.type === type && l.fn === fn && l.capture === capture)
    );
  }
  parentTarget(): FakeTarget | null {
    return null;
  }
  dispatchEvent(ev: FakeEvent): boolean {
    const path: FakeTarget[] = [];
    for (let t: FakeTarget | null = this; t; t = t.parentTarget()) path.push(t);
    ev.target = this;
    const run = (t: FakeTarget, capture: boolean) => {
      ev.currentTarget = t;
      for (const l of [...t.listeners]) {
        if (l.type !== ev.type || l.capture !== capture) continue;
        const win = (globalThis as any).window;
        const before = win.event;
        win.event = ev;
        try {
          if (typeof l.fn === "function") l.fn.call(t, ev);
          else l.fn.handleEvent(ev);
        } finally {
          win.event = before;
        }
        if (ev.stoppedNow) return;
      }
    };
    ev.eventPhase = 1;
    for (let i = path.length - 1; i >= 1 && !ev.stopped; i--) run(path[i], true);
    ev.eventPhase = 2;
    if (!ev.stopped) run(this, true);
    if (!ev.stopped) run(this, false);
    ev.eventPhase = 3;
    if (ev.bubbles) for (let i = 1; i < path.length && !ev.stopped; i++) run(path[i], false);
    ev.currentTarget = null;
    ev.eventPhase = 0;
    return !ev.defaultPrevented;
  }
}

class FakeNode extends FakeTarget {
  static ELEMENT_NODE = 1;
  static TEXT_NODE = 3;
  static COMMENT_NODE = 8;
  static DOCUMENT_NODE = 9;
  static DOCUMENT_FRAGMENT_NODE = 11;
  static DOCUMENT_POSITION_DISCONNECTED = 1;
  static DOCUMENT_POSITION_PRECEDING = 2;
  static DOCUMENT_POSITION_FOLLOWING = 4;
  static DOCUMENT_POSITION_CONTAINS = 8;
  static DOCUMENT_POSITION_CONTAINED_BY = 16;

  ownerDocument: any;
  nodeType: number;
  nodeName: string;
  parentNode: FakeNode | null = null;
  childNodes: FakeNode[] = [];
  data = "";

  constructor(doc: any, nodeType: number, nodeName: string) {
    super();
    this.ownerDocument = doc;
    this.nodeType = nodeType;
    this.nodeName = nodeName;
  }
  parentTarget(): FakeTarget | null {
    return this.parentNode;
  }
  get parentElement(): FakeNode | null {
    return this.parentNode && this.parentNode.nodeType === 1 ? this.parentNode : null;
  }
  get firstChild(): FakeNode | null {
    return this.childNodes[0] ?? null;
  }
  get lastChild(): FakeNode | null {
    return this.childNodes[this.childNodes.length - 1] ?? null;
  }
  get nextSibling(): FakeNode | null {
    const p = this.parentNode;
    return p ? (p.childNodes[p.childNodes.indexOf(this) + 1] ?? null) : null;
  }
  get previousSibling(): FakeNode | null {
    const p = this.parentNode;
    return p ? (p.childNodes[p.childNodes.indexOf(this) - 1] ?? null) : null;
  }
  get isConnected(): boolean {
    let n: FakeNode = this;
    while (n.parentNode) n = n.parentNode;
    return n.nodeType === 9;
  }
  contains(other: FakeNode | null): boolean {
    for (let n = other; n; n = n.parentNode) if (n === this) return true;
    return false;
  }
  detach(child: FakeNode) {
    const i = this.childNodes.indexOf(child);
    if (i >= 0) this.childNodes.splice(i, 1);
    child.parentNode = null;
    // As in Chromium: the element with the focus leaves, the body has it, and no event says so
    const doc = this.ownerDocument ?? this;
    if (doc.activeElement && child.contains(doc.activeElement)) doc.activeElement = doc.body;
  }
  appendChild(child: FakeNode): FakeNode {
    return this.insertBefore(child, null);
  }
  insertBefore(child: FakeNode, ref: FakeNode | null): FakeNode {
    if (child.nodeType === 11) {
      for (const c of [...child.childNodes]) this.insertBefore(c, ref);
      return child;
    }
    if (child.parentNode) child.parentNode.detach(child);
    const i = ref ? this.childNodes.indexOf(ref) : -1;
    if (i < 0) this.childNodes.push(child);
    else this.childNodes.splice(i, 0, child);
    child.parentNode = this;
    return child;
  }
  removeChild(child: FakeNode): FakeNode {
    this.detach(child);
    return child;
  }
  remove() {
    this.parentNode?.detach(this);
  }
  get nodeValue(): string | null {
    return this.nodeType === 3 || this.nodeType === 8 ? this.data : null;
  }
  set nodeValue(v: string | null) {
    this.data = String(v ?? "");
  }
  get textContent(): string {
    if (this.nodeType === 3) return this.data;
    if (this.nodeType === 8) return "";
    return this.childNodes.map((c) => c.textContent).join("");
  }
  set textContent(v: string) {
    if (this.nodeType === 3 || this.nodeType === 8) {
      this.data = String(v);
      return;
    }
    for (const c of [...this.childNodes]) this.detach(c);
    if (v !== "" && v != null) this.appendChild(this.ownerDocument.createTextNode(String(v)));
  }
  compareDocumentPosition(other: FakeNode): number {
    if (other === this) return 0;
    const chain = (n: FakeNode) => {
      const out: FakeNode[] = [];
      for (let x: FakeNode | null = n; x; x = x.parentNode) out.unshift(x);
      return out;
    };
    const a = chain(this);
    const b = chain(other);
    if (a[0] !== b[0]) return FakeNode.DOCUMENT_POSITION_DISCONNECTED;
    let i = 0;
    while (i < a.length && i < b.length && a[i] === b[i]) i++;
    if (i === a.length) return FakeNode.DOCUMENT_POSITION_CONTAINED_BY | FakeNode.DOCUMENT_POSITION_FOLLOWING;
    if (i === b.length) return FakeNode.DOCUMENT_POSITION_CONTAINS | FakeNode.DOCUMENT_POSITION_PRECEDING;
    const parent = a[i - 1];
    return parent.childNodes.indexOf(b[i]) > parent.childNodes.indexOf(a[i])
      ? FakeNode.DOCUMENT_POSITION_FOLLOWING
      : FakeNode.DOCUMENT_POSITION_PRECEDING;
  }
}

// --- Selectors: tag, #id, .class, [a], [a="v"], :not(...), :disabled, lists and descendants
function splitTop(sel: string, sep: RegExp): string[] {
  const out: string[] = [];
  let depth = 0;
  let quote: string | null = null;
  let cur = "";
  for (const ch of sel) {
    if (quote) {
      if (ch === quote) quote = null;
      cur += ch;
      continue;
    }
    if (ch === '"' || ch === "'") quote = ch;
    if (ch === "(" || ch === "[") depth++;
    if (ch === ")" || ch === "]") depth--;
    if (depth === 0 && sep.test(ch)) {
      if (cur.trim()) out.push(cur.trim());
      cur = "";
      continue;
    }
    cur += ch;
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

function matchCompound(el: FakeElement, compound: string): boolean {
  let rest = compound;
  const tag = /^([a-zA-Z][a-zA-Z0-9-]*|\*)/.exec(rest);
  if (tag) {
    if (tag[1] !== "*" && el.localName !== tag[1].toLowerCase()) return false;
    rest = rest.slice(tag[0].length);
  }
  while (rest.length > 0) {
    let m: RegExpExecArray | null;
    if ((m = /^#([\w-]+)/.exec(rest))) {
      if (el.getAttribute("id") !== m[1]) return false;
    } else if ((m = /^\.([\w-]+)/.exec(rest))) {
      if (!(el.getAttribute("class") ?? "").split(/\s+/).includes(m[1])) return false;
    } else if ((m = /^\[([\w-]+)(?:=["']?([^"'\]]*)["']?)?\]/.exec(rest))) {
      const v = el.getAttribute(m[1]);
      if (v === null || (m[2] !== undefined && v !== m[2])) return false;
    } else if (rest.startsWith(":not(")) {
      let depth = 0;
      let end = 5;
      for (; end < rest.length; end++) {
        if (rest[end] === "(") depth++;
        else if (rest[end] === ")") {
          if (depth === 0) break;
          depth--;
        }
      }
      if (matchCompound(el, rest.slice(5, end))) return false;
      rest = rest.slice(end + 1);
      continue;
    } else if ((m = /^:disabled/.exec(rest))) {
      if (!el.isDisabledControl()) return false;
    } else {
      throw new Error(`dom.ts: selector not understood: "${rest}" in "${compound}"`);
    }
    rest = rest.slice(m[0].length);
  }
  return true;
}

function matchComplex(el: FakeElement, selector: string): boolean {
  const parts = splitTop(selector, /\s/);
  if (!matchCompound(el, parts[parts.length - 1])) return false;
  let i = parts.length - 2;
  for (let n = el.parentNode; i >= 0 && n && n.nodeType === 1; n = n.parentNode) {
    if (matchCompound(n as FakeElement, parts[i])) i--;
  }
  return i < 0;
}

function matchesSelector(el: FakeElement, selector: string): boolean {
  return splitTop(selector, /,/).some((s) => matchComplex(el, s));
}

class FakeStyle {
  [prop: string]: unknown;
  setProperty(name: string, value: string) {
    this[name] = String(value);
  }
  removeProperty(name: string) {
    delete this[name];
  }
  getPropertyValue(name: string): string {
    return typeof this[name] === "string" ? (this[name] as string) : "";
  }
}

class FakeElement extends FakeNode {
  localName: string;
  namespaceURI: string;
  attrs = new Map<string, string>();
  style = new FakeStyle();
  scrollTop = 0;
  scrollLeft = 0;
  clientHeight = 0;
  clientWidth = 0;
  scrollHeight = 0;
  scrollWidth = 0;
  checked = false;
  selected = false;
  defaultSelected = false;
  private ownValue: string | null = null;
  [extra: string]: unknown;

  /** A field's value; an option's, its own or its text; a list's, its option chosen. */
  get value(): string {
    if (this.ownValue !== null) return this.ownValue;
    if (this.localName === "option") return this.getAttribute("value") ?? this.textContent;
    if (this.localName === "select") return this.options[this.selectedIndex]?.value ?? "";
    return this.getAttribute("value") ?? "";
  }
  set value(v: string) {
    if (this.localName === "select") {
      this.selectedIndex = this.options.findIndex((o) => o.value === String(v));
      return;
    }
    this.ownValue = String(v);
  }
  get options(): FakeElement[] {
    return this.localName === "select" ? this.querySelectorAll("option") : [];
  }
  get selectedIndex(): number {
    const options = this.options;
    const at = options.findIndex((o) => o.selected);
    return at >= 0 ? at : options.length > 0 ? 0 : -1;
  }
  set selectedIndex(at: number) {
    this.options.forEach((o, i) => {
      o.selected = i === at;
    });
  }

  constructor(doc: any, tag: string, ns: string = HTML_NS) {
    super(doc, 1, ns === HTML_NS ? tag.toUpperCase() : tag);
    this.localName = ns === HTML_NS ? tag.toLowerCase() : tag;
    this.namespaceURI = ns;
  }
  get tagName(): string {
    return this.nodeName;
  }
  get children(): FakeElement[] {
    return this.childNodes.filter((c) => c.nodeType === 1) as FakeElement[];
  }
  get firstElementChild(): FakeElement | null {
    return this.children[0] ?? null;
  }
  setAttribute(name: string, value: string) {
    this.attrs.set(name.toLowerCase(), String(value));
  }
  getAttribute(name: string): string | null {
    return this.attrs.get(name.toLowerCase()) ?? null;
  }
  hasAttribute(name: string): boolean {
    return this.attrs.has(name.toLowerCase());
  }
  removeAttribute(name: string) {
    this.attrs.delete(name.toLowerCase());
  }
  get className(): string {
    return this.getAttribute("class") ?? "";
  }
  set className(v: string) {
    this.setAttribute("class", v);
  }
  get id(): string {
    return this.getAttribute("id") ?? "";
  }
  get disabled(): boolean {
    return this.hasAttribute("disabled");
  }
  set disabled(v: boolean) {
    if (v) this.setAttribute("disabled", "");
    else this.removeAttribute("disabled");
  }
  get type(): string {
    return this.getAttribute("type") ?? (this.localName === "button" ? "submit" : "text");
  }
  set type(v: string) {
    this.setAttribute("type", v);
  }
  isDisabledControl(): boolean {
    return FORM_CONTROLS.includes(this.localName) && this.disabled;
  }
  takesFocus(): boolean {
    if (this.isDisabledControl()) return false;
    if (FORM_CONTROLS.includes(this.localName)) return true;
    if (this.localName === "a" && this.hasAttribute("href")) return true;
    return this.hasAttribute("tabindex");
  }
  matches(selector: string): boolean {
    return matchesSelector(this, selector);
  }
  closest(selector: string): FakeElement | null {
    for (let n: FakeNode | null = this; n && n.nodeType === 1; n = n.parentNode) {
      if (matchesSelector(n as FakeElement, selector)) return n as FakeElement;
    }
    return null;
  }
  querySelectorAll(selector: string): FakeElement[] {
    const out: FakeElement[] = [];
    const walk = (n: FakeNode) => {
      for (const c of n.childNodes) {
        if (c.nodeType !== 1) continue;
        if (matchesSelector(c as FakeElement, selector)) out.push(c as FakeElement);
        walk(c);
      }
    };
    walk(this);
    return out;
  }
  querySelector(selector: string): FakeElement | null {
    return this.querySelectorAll(selector)[0] ?? null;
  }
  getClientRects(): unknown[] {
    return this.isConnected ? [{ top: 0, left: 0, bottom: 0, right: 0 }] : [];
  }
  /** An empty box, moved up and left by what the pages around it have scrolled. */
  getBoundingClientRect() {
    let x = 0;
    let y = 0;
    for (let n = this.parentNode; n && n.nodeType === 1; n = n.parentNode) {
      x -= (n as FakeElement).scrollLeft;
      y -= (n as FakeElement).scrollTop;
    }
    return { top: y, left: x, bottom: y, right: x, width: 0, height: 0, x, y };
  }
  scrollIntoView() {}
  /** Moves the page: what draws only the rows on screen reads it on the scroll event. */
  scrollTo(to?: number | { top?: number; left?: number }, y?: number) {
    const top = typeof to === "number" ? y : to?.top;
    const left = typeof to === "number" ? to : to?.left;
    if (typeof top === "number") this.scrollTop = top;
    if (typeof left === "number") this.scrollLeft = left;
    this.dispatchEvent(new FakeEvent("scroll"));
  }
  focus() {
    const doc = this.ownerDocument;
    if (!this.isConnected || !this.takesFocus() || doc.activeElement === this) return;
    const before = doc.activeElement;
    if (before && before !== doc.body) {
      doc.activeElement = doc.body;
      before.dispatchEvent(new FakeEvent("blur"));
      before.dispatchEvent(new FakeEvent("focusout", { bubbles: true, relatedTarget: this }));
    }
    doc.activeElement = this;
    this.dispatchEvent(new FakeEvent("focus"));
    this.dispatchEvent(new FakeEvent("focusin", { bubbles: true, relatedTarget: before }));
  }
  blur() {
    const doc = this.ownerDocument;
    if (doc.activeElement !== this) return;
    doc.activeElement = doc.body;
    this.dispatchEvent(new FakeEvent("blur"));
    this.dispatchEvent(new FakeEvent("focusout", { bubbles: true }));
  }
  click() {
    if (this.isDisabledControl()) return;
    this.dispatchEvent(
      new FakeEvent("click", { bubbles: true, cancelable: true, button: 0, detail: 1 })
    );
  }
}

class FakeDocument extends FakeNode {
  documentElement: FakeElement;
  head: FakeElement;
  body: FakeElement;
  activeElement: FakeElement;
  defaultView: any = null;
  title = "";
  // React looks for these to know the browser has the events (or it falls back to IE's)
  oninput = null;
  onscrollend = null;

  constructor() {
    super(null, 9, "#document");
    this.documentElement = new FakeElement(this, "html");
    this.head = new FakeElement(this, "head");
    this.body = new FakeElement(this, "body");
    this.insertBefore(this.documentElement, null);
    this.documentElement.appendChild(this.head);
    this.documentElement.appendChild(this.body);
    this.activeElement = this.body;
  }
  parentTarget(): FakeTarget | null {
    return (globalThis as any).window;
  }
  createElement(tag: string) {
    return new FakeElement(this, tag);
  }
  createElementNS(ns: string, tag: string) {
    return new FakeElement(this, tag, ns);
  }
  createTextNode(data: string) {
    const n = new FakeNode(this, 3, "#text");
    n.data = String(data);
    return n;
  }
  createComment(data: string) {
    const n = new FakeNode(this, 8, "#comment");
    n.data = String(data);
    return n;
  }
  querySelectorAll(selector: string) {
    return this.documentElement.querySelectorAll(selector);
  }
  querySelector(selector: string) {
    return this.documentElement.querySelector(selector);
  }
  getElementById(id: string) {
    return this.querySelector(`#${id}`);
  }
}

class FakeWindow extends FakeTarget {
  [prop: string]: unknown;
}

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

const win = new FakeWindow();
const doc = new FakeDocument();
doc.defaultView = win;
Object.assign(win, {
  window: win,
  document: doc,
  event: undefined,
  innerWidth: 1280,
  innerHeight: 800,
  screen: { width: 1920, height: 1080 },
  devicePixelRatio: 1,
  navigator: (globalThis as any).navigator,
  setTimeout,
  clearTimeout,
  setInterval,
  clearInterval,
  requestAnimationFrame: (cb: (t: number) => void) => setTimeout(() => cb(Date.now()), 0),
  cancelAnimationFrame: (id: number) => clearTimeout(id),
  getComputedStyle: () => ({
    gridTemplateColumns: "",
    overflowX: "visible",
    overflowY: "visible",
    scrollMarginTop: "0px",
    scrollMarginBottom: "0px",
    getPropertyValue: () => "",
  }),
  matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
  location: { href: "http://localhost/", protocol: "http:", host: "localhost" },
  Node: FakeNode,
  Element: FakeElement,
  HTMLElement: FakeElement,
  HTMLIFrameElement: class HTMLIFrameElement {},
  HTMLSelectElement: class HTMLSelectElement {},
  HTMLInputElement: class HTMLInputElement {},
  ResizeObserver: FakeResizeObserver,
  Event: FakeEvent,
  KeyboardEvent: FakeEvent,
  MouseEvent: FakeEvent,
  FocusEvent: FakeEvent,
});

const g = globalThis as any;
for (const key of [
  "window",
  "document",
  "Node",
  "Element",
  "HTMLElement",
  "HTMLIFrameElement",
  "HTMLSelectElement",
  "HTMLInputElement",
  "ResizeObserver",
  "Event",
  "KeyboardEvent",
  "MouseEvent",
  "FocusEvent",
  "requestAnimationFrame",
  "cancelAnimationFrame",
  "getComputedStyle",
  "innerWidth",
  "innerHeight",
  "location",
  "matchMedia",
]) {
  g[key] = win[key];
}
// React's act() environment: updates flushed inside act(), and no warning about it
g.IS_REACT_ACT_ENVIRONMENT = true;

export const fakeDocument = doc as unknown as Document;
export const fakeWindow = win as unknown as Window;
