// Stands in for the Rust side when a window runs in a plain browser. Loaded
// only by vite.verify.config.ts, before the page's own script; it is never part
// of the app build.

import { emit as tauriEmit } from "@tauri-apps/api/event";
import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Settings } from "../shared/types";
import { createBackend, defaultSettings, merge } from "./fixtures";
import { SCENES } from "./scenes";
import sampleVideo from "./sample.mp4?url";

export interface VerifyReport {
  scene: string;
  ready: boolean;
  /** Something inside #root can be seen (not transparent, not zero-sized). */
  drawn: boolean;
  /** console.error, uncaught errors and what the page reports to the Rust log. */
  errors: string[];
  /** RPCs of a module or method that the preview does not know. */
  unknown: string[];
}

export interface VerifyHandle {
  calls: { method: string; args: unknown }[];
  emit: (event: string, payload?: unknown) => Promise<void>;
  report: () => VerifyReport;
}

declare global {
  interface Window {
    __verify: VerifyHandle;
  }
}

const params = new URLSearchParams(location.search);
const page = location.pathname.replace(/^\/|\.html$/g, "");
const scene = SCENES.find((s) => s.id === params.get("scene")) ?? SCENES.find((s) => s.page === page);
const errors = new Set<string>();
const unknown = new Set<string>();
const calls: VerifyHandle["calls"] = [];
let ready = false;

const text = (e: unknown) => (e instanceof Error ? `${e.name}: ${e.message}` : typeof e === "string" ? e : (JSON.stringify(e) ?? String(e)));
const nativeError = console.error.bind(console);
console.error = (...args: unknown[]) => {
  errors.add(args.map(text).join(" ").slice(0, 600));
  nativeError(...args);
};
window.addEventListener("error", (e) => errors.add(`uncaught: ${e.message}`));
window.addEventListener("unhandledrejection", (e) => errors.add(`unhandled rejection: ${text(e.reason)}`));

const emit = (event: string, payload?: unknown) => tauriEmit(event, payload);

// Popups close when they lose focus. In the gallery the frames take it from
// each other, so there the page never hears about it.
if (window.parent !== window) window.addEventListener("blur", (e) => e.stopImmediatePropagation(), true);

// `?mode=light` and `?power=light` open any scene with that look.
let current: Settings = merge(defaultSettings, {
  appearance: Object.fromEntries(["mode", "power"].flatMap((k) => (params.get(k) ? [[k, params.get(k)]] : []))),
});
const backend = createBackend(scene?.id ?? page, {
  get: () => current,
  set: (next) => {
    current = next;
    void emit("settings:changed", next);
    return next;
  },
}) as Record<string, Record<string, unknown>>;

function answer(module: string, method: string, args: unknown): unknown {
  calls.push({ method: `${module}.${method}`, args });
  if (module === "app" && method === "clientLog") errors.add(`clientLog: ${(args as { message: string }).message.slice(0, 600)}`);
  if (module === "app" && method === "windowReady" && !ready) {
    ready = true;
    window.setTimeout(() => scene?.play?.(emit), 60);
  }
  const group = backend[module];
  if (!group) {
    unknown.add(`${module}.${method}`);
    return true;
  }
  const fixture = group[method];
  if (fixture === undefined) return true;
  return structuredClone(typeof fixture === "function" ? (fixture as (a: unknown) => unknown)(args ?? {}) : fixture);
}

mockWindows(scene?.label ?? page);
mockConvertFileSrc("windows");
mockIPC(
  (cmd, payload) => {
    if (cmd === "rpc") {
      const p = payload as { module: string; method: string; args: unknown };
      return answer(p.module, p.method, p.args);
    }
    if (cmd === "rpc_bin") return answer("capture", "outputPixels", null);
    calls.push({ method: cmd, args: payload });
    return cmd.endsWith("|is_maximized") ? false : null;
  },
  { shouldMockEvents: true },
);

// Rust serves pictures from ct.localhost and files from asset.localhost.
const internals = (window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (path: string, protocol?: string) => string } }).__TAURI_INTERNALS__;
const nativeConvert = internals.convertFileSrc;
internals.convertFileSrc = (path, protocol) => (/\.(mp4|mov|webm)$/i.test(path) ? sampleVideo : nativeConvert(path, protocol));

let picture = "";
/** A fake desktop, so captures and thumbnails have something to show. */
function fakePicture(): string {
  if (picture) return picture;
  const c = document.createElement("canvas");
  c.width = 1280;
  c.height = 720;
  const g = c.getContext("2d");
  if (!g) return "data:,";
  const box = (x: number, y: number, w: number, h: number, color: string) => {
    g.fillStyle = color;
    g.fillRect(x, y, w, h);
  };
  box(0, 0, 1280, 720, "#3b4a5a");
  box(90, 70, 640, 430, "#f4f4f2");
  box(90, 70, 640, 34, "#d9d9d6");
  box(560, 230, 600, 400, "#1f2328");
  box(560, 230, 600, 34, "#30363d");
  box(0, 676, 1280, 44, "#14181d");
  g.font = "20px sans-serif";
  g.fillStyle = "#222";
  g.fillText("Documento de prueba", 120, 150);
  g.fillStyle = "#9fe3d8";
  g.fillText("> npm run verify", 590, 310);
  return (picture = c.toDataURL("image/png"));
}
const swap = (url: string) => (url.startsWith("http://ct.localhost/") ? fakePicture() : url);
const src = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, "src");
if (src?.set && src.get) {
  const { get, set } = src;
  Object.defineProperty(HTMLImageElement.prototype, "src", { ...src, get, set(this: HTMLImageElement, v: string) { set.call(this, swap(v)); } });
}
const nativeSetAttribute = Element.prototype.setAttribute;
HTMLImageElement.prototype.setAttribute = function (name: string, value: string) {
  nativeSetAttribute.call(this, name, name === "src" ? swap(String(value)) : value);
};

/** A leaf the user can see: `checkVisibility` also catches a transparent parent. */
function visible(el: Element): boolean {
  if (el.childElementCount > 0) return false;
  const box = el.getBoundingClientRect();
  return box.width > 0 && box.height > 0 && el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
}

window.__verify = {
  calls,
  emit,
  report: () => ({
    scene: scene?.id ?? page,
    ready,
    drawn: scene?.restsEmpty === true || [...document.querySelectorAll("#root *")].some(visible),
    errors: [...errors],
    unknown: [...unknown],
  }),
};
