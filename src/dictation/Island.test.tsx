// The dictation island (approved design): a black pill at the top of the
// screen with the turquoise "Flujo" light on its border. It shows what the
// dictation is doing and is gone when nothing is happening.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ISLAND_SCALE, Island, type IslandProps } from "./Island";

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const handlers = () => ({ onStop: vi.fn(), onPause: vi.fn(), onResume: vi.fn(), onMute: vi.fn() });

async function show(p: Partial<IslandProps>) {
  const h = handlers();
  await act(async () => root.render(<Island state="listening" elapsedMs={0} muted={false} level={0} delivery={null} {...h} {...p} />));
  return h;
}
const island = () => host.querySelector<HTMLElement>(".isl")!;

// The light is drawn on a canvas; jsdom has none, so a stub context records
// the pictures it draws (each one starts by clearing the canvas).
type Segment = { x: number; color: string; width: number };
function stubCanvas() {
  let draws = 0;
  let picture: Segment[] = [];
  const pen = { strokeStyle: "", lineWidth: 0 };
  const calls: Record<string, (...a: number[]) => void> = {
    clearRect: () => {
      draws++;
      picture = [];
    },
    moveTo: (x) => void picture.push({ x, color: pen.strokeStyle, width: pen.lineWidth }),
  };
  const ctx = new Proxy(pen, { get: (t, k) => (k in t ? t[k as keyof typeof t] : (calls[k as string] ?? (() => {}))) });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx as unknown as CanvasRenderingContext2D);
  return Object.assign(() => draws, {
    /** Indexes of the segments lit enough to see (the dim rim is 1 px). */
    lit: () => picture.flatMap((p, i) => (p.width > 1.3 ? [i] : [])),
    picture: () => picture,
    /** Leftmost point of the rim: the pill's edge plus the canvas margin. */
    left: () => Math.min(...picture.map((p) => p.x)),
  });
}

// Frames run on demand, 16 ms apart, so a test can count what each one draws.
function frames() {
  const queue: FrameRequestCallback[] = [];
  vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation((cb) => queue.push(cb));
  let t = 0;
  return (n: number) => {
    t = Math.max(t, performance.now());
    for (let i = 0; i < n; i++) queue.shift()?.((t += 16));
  };
}

/** How far each side of the pill is drawn in from the widest island, in px. */
const inset = () => parseFloat(island().style.getPropertyValue("--isl-inset"));
/** Canvas margin (6) plus half the rim line (0.75). */
const RIM = 6.75;

describe("Island light in Liviano", () => {
  afterEach(() => {
    delete document.documentElement.dataset.lite;
    vi.restoreAllMocks();
  });

  it("runs a frame loop normally", async () => {
    stubCanvas();
    const raf = vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 1);
    await show({ state: "listening" });
    expect(raf).toHaveBeenCalled();
  });

  it("draws the rim once per state, with no frame loop", async () => {
    const strokes = stubCanvas();
    const raf = vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 1);
    document.documentElement.dataset.lite = "on";
    await show({ state: "listening" });
    expect(raf).not.toHaveBeenCalled();
    const first = strokes();
    expect(first).toBeGreaterThan(0);
    await show({ state: "listening", level: 0.8 });
    expect(strokes()).toBe(first);
    await show({ state: "transcribing" });
    expect(strokes()).toBeGreaterThan(first);
    expect(raf).not.toHaveBeenCalled();
  });

  it("draws the rim at the new shape at once, with no morph", async () => {
    const rim = stubCanvas();
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 1);
    document.documentElement.dataset.lite = "on";
    await show({ state: "listening" });
    expect(rim.left()).toBeCloseTo(4 + RIM, 0);
    await show({ state: "transcribing" });
    expect(inset()).toBe(42);
    expect(rim.left()).toBeCloseTo(42 + RIM, 0);
  });
});

describe("Island light in Completo", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("leaves a still rim alone instead of drawing it again every frame", async () => {
    const draws = stubCanvas();
    const run = frames();
    await show({ state: "paused" });
    run(10);
    expect(draws()).toBe(1);
  });

  it("holds the rim still under reduced motion while the voice bars follow the voice", async () => {
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduce"), media: q }));
    const draws = stubCanvas();
    const run = frames();
    await show({ state: "listening", level: 0.8 });
    const bar = () => parseFloat(host.querySelectorAll<HTMLElement>(".isl__bars i")[5].style.transform.replace("scaleY(", ""));
    run(1);
    const quiet = bar();
    run(9);
    expect(bar()).toBeGreaterThan(quiet);
    expect(draws()).toBe(1);
  });

  it("draws the rim again whenever what it shows changes", async () => {
    const draws = stubCanvas();
    const run = frames();
    await show({ state: "paused" });
    run(3);
    let before = draws();
    // The dim paused light goes out.
    await show({ state: "listening" });
    run(1);
    expect(draws()).toBe(before + 1);
    before = draws();
    // The same dark rim turns red.
    await show({ state: "error" });
    run(1);
    expect(draws()).toBe(before + 1);
    // Pulses run round the rim while transcribing: every frame is new.
    await show({ state: "transcribing" });
    run(40);
    before = draws();
    run(10);
    expect(draws()).toBe(before + 10);
  });

  it("draws the rim again when the browser hands back a blank canvas", async () => {
    const draws = stubCanvas();
    const run = frames();
    await show({ state: "paused" });
    run(3);
    const before = draws();
    host.querySelector(".isl__rim")!.dispatchEvent(new Event("contextrestored"));
    run(1);
    expect(draws()).toBe(before + 1);
  });
});

describe("Island light after stop", () => {
  afterEach(() => vi.restoreAllMocks());

  it("is lit on the first frame after stop, with no dark gap", async () => {
    const rim = stubCanvas();
    const run = frames();
    await show({ state: "listening" });
    run(5);
    expect(rim.lit()).toEqual([]);
    await show({ state: "transcribing" });
    run(1);
    expect(rim.lit().length).toBeGreaterThan(0);
  });

  it("lets the pulses of the voice finish their run", async () => {
    const rim = stubCanvas();
    const run = frames();
    await show({ state: "listening", level: 1 });
    run(60);
    // The voice pulse is well round the rim by now.
    const far = Math.max(...rim.lit());
    expect(far).toBeGreaterThan(20);
    await show({ state: "transcribing" });
    run(1);
    expect(Math.max(...rim.lit())).toBeGreaterThanOrEqual(far);
    // And the first working pulse leaves the top centre at the same time.
    expect(Math.min(...rim.lit())).toBeLessThan(10);
  });

  it("starts a new dictation with a clean rim", async () => {
    const rim = stubCanvas();
    const run = frames();
    await show({ state: "transcribing" });
    run(30);
    await show({ state: "listening" });
    run(1);
    expect(rim.lit()).toEqual([]);
  });
});

describe("Island shape", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("comes in at the width of its state", async () => {
    stubCanvas();
    const run = frames();
    await show({ state: "listening" });
    run(1);
    expect(inset()).toBe(4);
  });

  it("morphs in under 0.3 s, the rim on its edge at every frame", async () => {
    const rim = stubCanvas();
    const run = frames();
    await show({ state: "listening" });
    run(5);
    await show({ state: "transcribing" });
    const seen: number[] = [];
    for (let i = 0; i < 19; i++) {
      run(1);
      seen.push(inset());
      expect(rim.left()).toBeCloseTo(inset() + RIM, 0);
    }
    expect(seen[0]).toBeGreaterThan(4);
    expect(seen[0]).toBeLessThan(42);
    expect(seen).toEqual([...seen].sort((a, b) => a - b));
    expect(seen[18]).toBe(42);
  });

  it("changes course from wherever it is, without a jump", async () => {
    stubCanvas();
    const run = frames();
    await show({ state: "listening" });
    run(5);
    await show({ state: "transcribing" });
    run(4);
    const midway = inset();
    expect(midway).toBeLessThan(42);
    await show({ state: "done", delivery: "pasted" });
    run(1);
    expect(inset()).toBeGreaterThanOrEqual(midway);
    expect(inset() - midway).toBeLessThan((66 - midway) / 2);
    run(20);
    expect(inset()).toBe(66);
  });

  it("never resizes the canvas while the pill changes width", async () => {
    stubCanvas();
    const run = frames();
    const resized = vi.spyOn(HTMLCanvasElement.prototype, "width", "set");
    await show({ state: "listening" });
    run(3);
    expect(resized).toHaveBeenCalledTimes(1);
    // Widest state (280 x 48) plus the light's margin.
    expect(resized).toHaveBeenCalledWith(292);
    for (const state of ["paused", "listening", "transcribing", "done", "error"] as const) {
      await show({ state, delivery: "pasted" });
      run(8);
    }
    expect(resized).toHaveBeenCalledTimes(1);
  });

  it("sizes the canvas again when the zoom or the monitor's pixel ratio changes", async () => {
    stubCanvas();
    const run = frames();
    const resized = vi.spyOn(HTMLCanvasElement.prototype, "width", "set");
    await show({ state: "listening" });
    run(2);
    await show({ state: "listening", scale: 1.25 });
    run(2);
    expect(resized).toHaveBeenLastCalledWith(365);
    // Dragged to a monitor at 200 %.
    vi.stubGlobal("devicePixelRatio", 2);
    run(2);
    expect(resized).toHaveBeenLastCalledWith(730);
    expect(resized).toHaveBeenCalledTimes(3);
  });

  it("snaps to the new width under reduced motion", async () => {
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduce"), media: q }));
    stubCanvas();
    const run = frames();
    await show({ state: "listening" });
    run(2);
    await show({ state: "transcribing" });
    run(1);
    expect(inset()).toBe(42);
  });

  it("keeps its words and width while it fades out", async () => {
    stubCanvas();
    const run = frames();
    await show({ state: "done", delivery: "pasted" });
    run(2);
    await show({ state: "idle", delivery: null });
    run(5);
    expect(island().dataset.shown).toBe("false");
    expect(island().dataset.state).toBe("done");
    expect(island().textContent).toContain("Pegado");
    expect(inset()).toBe(66);
  });

  it("keeps the clock it had when a recording is discarded", async () => {
    await show({ state: "listening", elapsedMs: 5000 });
    await show({ state: "idle", elapsedMs: 0 });
    expect(island().textContent).toContain("0:05");
  });

  it("morphs from the fading pill when the next dictation starts at once", async () => {
    stubCanvas();
    const run = frames();
    await show({ state: "done", delivery: "pasted" });
    run(2);
    await show({ state: "idle" });
    await show({ state: "listening" });
    run(1);
    expect(inset()).toBeGreaterThan(4);
  });
});

describe("Island waiting for the delivery", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("keeps the transcribing face until it is known where the text went", async () => {
    await show({ state: "done", delivery: null });
    expect(island().textContent).toContain("Transcribiendo");
    expect(island().dataset.state).toBe("transcribing");
    await show({ state: "done", delivery: "pasted" });
    expect(island().textContent).toContain("Pegado");
    expect(island().dataset.state).toBe("done");
  });

  it("gives up waiting after 3 s and says it is done", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await show({ state: "done", delivery: null });
    await act(async () => void vi.advanceTimersByTime(2900));
    expect(island().textContent).toContain("Transcribiendo");
    await act(async () => void vi.advanceTimersByTime(200));
    expect(island().textContent).toContain("Listo");
  });

  it("shows the whole rim green about half a second before a pasted dictation leaves", async () => {
    const rim = stubCanvas();
    const run = frames();
    await show({ state: "done", delivery: null });
    run(3);
    await show({ state: "done", delivery: "pasted" });
    // Rust leaves 1400 ms after Ctrl+V: full by 1000 ms (63 frames).
    run(63);
    expect(rim.lit()).toHaveLength(160);
  });
});

describe("Island motion", () => {
  // Vitest empties imported stylesheets: read the file itself.
  let css = "";
  let windowCss = "";
  beforeEach(async () => {
    const fs = (await import(/* @vite-ignore */ "node:fs" as string)) as { readFileSync: (p: string, enc: string) => string };
    const read = (file: string) => fs.readFileSync(`${(import.meta as unknown as { dirname: string }).dirname}/${file}`, "utf8");
    css = read("island.css");
    windowCss = read("dictation.css");
  });
  const rule = (text: string, selector: string) => text.split(`\n${selector} {`)[1].split("}")[0];
  /** Seconds each property of a rule's transition takes. */
  const seconds = (body: string) => Object.fromEntries([...(body.match(/transition:([^;]+);/)?.[1] ?? "").matchAll(/([a-z-]+) ([\d.]+)s/g)].map((m) => [m[1], +m[2]]));

  // Widths are never animated: the shape moves by transform and clipping.
  it("never transitions a layout property, and moves in under 0.3 s", () => {
    const moving = [...css.matchAll(/transition:\s*([^;]+);/g)].map((m) => m[1]).join();
    expect(seconds(rule(css, ".isl")).transform).toBeLessThan(0.3);
    expect(moving).not.toMatch(/width|height|padding|margin|left|top/);
  });

  // The window ends a few px above the pill: one that comes from further up
  // is cut by a straight edge, and looks like it starts halfway.
  it("comes and goes inside its window, never cut by the edge", () => {
    const away = rule(css, '.isl[data-shown="false"]');
    const up = -Math.min(0, parseFloat(away.match(/translateY\((-?[\d.]+)px\)/)?.[1] ?? "0"));
    const room = parseFloat(rule(windowCss, ".dw--island").match(/padding:\s*([\d.]+)px/)![1]);
    expect(up * ISLAND_SCALE.max).toBeLessThanOrEqual(room);
    // It shrinks toward the top edge it hangs from.
    expect(rule(css, ".isl")).toMatch(/transform-origin: 50% 0;/);
  });

  it("is solid almost at once, and gone before Rust hides the window (220 ms)", () => {
    expect(seconds(rule(css, ".isl")).opacity).toBeLessThanOrEqual(0.14);
    const out = seconds(rule(css, '.isl[data-shown="false"]'));
    expect(out.opacity).toBeLessThanOrEqual(0.2);
    expect(out.transform).toBeLessThanOrEqual(0.2);
  });

  it("brings the content in at once, with no delay", () => {
    const times = [...css.matchAll(/animation:\s*isl-in([^;]+);/g)].map((m) => m[1].match(/[\d.]+s/g));
    expect(times).toEqual([["0.29s"]]);
    expect(css).not.toContain("animation-delay");
  });
});

describe("Island size", () => {
  const zoom = () => island().style.getPropertyValue("--isl-zoom");

  it("is drawn at the chosen size", async () => {
    await show({ scale: 1.15 });
    expect(zoom()).toBe("1.15");
  });

  it("never gets smaller than legible or larger than a pill", async () => {
    await show({ scale: 0.3 });
    expect(zoom()).toBe(String(ISLAND_SCALE.min));
    await show({ scale: 9 });
    expect(zoom()).toBe(String(ISLAND_SCALE.max));
  });

  it("is full size when no size is given", async () => {
    await show({});
    expect(zoom()).toBe("1");
  });
});
const button = (name: string) => host.querySelector<HTMLButtonElement>(`button[aria-label='${name}']`);

/** The text a screen reader takes from `el`: aria-hidden parts are left out. */
function spoken(el: Element): string {
  if (el.getAttribute("aria-hidden") === "true") return "";
  return [...el.childNodes].map((n) => (n instanceof Element ? spoken(n) : n.nodeType === Node.TEXT_NODE ? (n.textContent ?? "") : "")).join("");
}

describe("Island", () => {
  it('is dragged by its body, never by its keys', async () => {
    const onDragStart = vi.fn();
    await show({ state: 'listening', onDragStart });
    const down = (el: Element) => act(async () => { el.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0 })); });
    await down(host.querySelector('.isl__body')!);
    expect(onDragStart).toHaveBeenCalledTimes(1);
    await down(button('Detener y transcribir')!);
    expect(onDragStart).toHaveBeenCalledTimes(1);
  });

  it("while listening shows the time and stops, pauses and mutes", async () => {
    const h = await show({ state: "listening", elapsedMs: 5000 });
    expect(island().dataset.shown).toBe("true");
    expect(island().textContent).toContain("0:05");
    await act(async () => button("Detener y transcribir")!.click());
    await act(async () => button("Pausar")!.click());
    await act(async () => button("Silenciar")!.click());
    expect(h.onStop).toHaveBeenCalledTimes(1);
    expect(h.onPause).toHaveBeenCalledTimes(1);
    expect(h.onMute).toHaveBeenCalledWith(true);
  });

  // The window never takes focus, so the island speaks through its live
  // region; the clock changes every second and would be read out each time.
  it("announces what it is doing, never the ticking clock", async () => {
    await show({ state: "listening", elapsedMs: 5000 });
    const region = host.querySelector("[role='status']")!;
    expect(island().textContent).toContain("0:05");
    expect(spoken(region)).not.toContain("0:05");
    await show({ state: "paused", elapsedMs: 6000 });
    expect(spoken(region)).toContain("En pausa");
    expect(spoken(region)).not.toContain("0:06");
  });

  it("when paused says so and resumes", async () => {
    const h = await show({ state: "paused", elapsedMs: 12000 });
    expect(island().textContent).toContain("En pausa");
    await act(async () => button("Reanudar")!.click());
    expect(h.onResume).toHaveBeenCalledTimes(1);
  });

  it("muted offers to turn the microphone back on", async () => {
    const h = await show({ state: "listening", muted: true });
    expect(island().textContent).toContain("Silenciado");
    await act(async () => button("Activar micrófono")!.click());
    expect(h.onMute).toHaveBeenCalledWith(false);
  });

  it("says it is transcribing, with no buttons", async () => {
    await show({ state: "transcribing" });
    expect(island().textContent).toContain("Transcribiendo");
    expect(host.querySelectorAll("button").length).toBe(0);
  });

  it("says where the text went when it is done", async () => {
    await show({ state: "done", delivery: "pasted" });
    expect(island().textContent).toContain("Pegado");
    await show({ state: "done", delivery: "copied" });
    expect(island().textContent).toContain("Copiado");
  });

  it("is hidden when nothing is happening", async () => {
    await show({ state: "idle" });
    expect(island().dataset.shown).toBe("false");
    expect(island().getAttribute("aria-hidden")).toBe("true");
  });
});

describe("Island frame pace", () => {
  afterEach(() => vi.restoreAllMocks());

  it("reports how smooth it ran once, when the dictation is gone", async () => {
    stubCanvas();
    let next: FrameRequestCallback = () => {};
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation((f) => ((next = f), 1));
    vi.spyOn(performance, "now").mockReturnValue(0);
    const onPace = vi.fn();
    await show({ state: "listening", onPace });
    for (const t of [16, 32, 132]) next(t);
    await show({ state: "transcribing", onPace });
    next(148);
    expect(onPace).not.toHaveBeenCalled();
    await show({ state: "idle", onPace });
    expect(onPace).toHaveBeenCalledTimes(1);
    expect(onPace).toHaveBeenCalledWith({ frames: 3, late: 1, worstMs: 100, p95: 100 });
  });
});
