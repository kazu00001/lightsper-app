// Opens every scene in its own frame and sums up what went wrong.
// `?only=tray,settings-app` narrows by scene id or page; other parameters
// (`mode=light`, `power=light`) go to every scene.

import type { VerifyReport } from "./mock";
import { SCENES, sceneUrl, type Scene } from "./scenes";

const { only, ...extra } = Object.fromEntries(new URLSearchParams(location.search)) as Record<string, string>;
const wanted = only?.split(",");
const scenes = SCENES.filter((s) => !wanted || wanted.includes(s.id) || wanted.includes(s.page));

const summary = document.getElementById("summary") as HTMLElement;
const list = document.getElementById("scenes") as HTMLElement;

/** How long a scene may take to report ready, to show something, and to finish its entrance. */
const READY_MS = 20_000;
const DRAW_MS = 6_000;
const SETTLE_MS = 700;
/** Frames loading at once: a dev server serves each module on its own. */
const LANES = 4;

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function open(scene: Scene): Promise<VerifyReport> {
  const figure = document.createElement("figure");
  const caption = document.createElement("figcaption");
  const link = document.createElement("a");
  const frame = document.createElement("iframe");
  link.href = frame.src = sceneUrl(scene, extra);
  link.textContent = scene.id;
  [frame.width, frame.height] = scene.size.map(String);
  // A frame is see-through only when it shares the page's colour scheme.
  frame.style.colorScheme = extra.mode === "light" ? "light" : "dark";
  caption.append(link);
  figure.append(caption, frame);
  list.append(figure);

  const read = () => frame.contentWindow?.__verify?.report();
  const until = async (done: () => boolean | undefined, ms: number) => {
    const limit = Date.now() + ms;
    while (!done() && Date.now() < limit) await wait(100);
  };
  await until(() => read()?.ready, READY_MS);
  await until(() => read()?.drawn, DRAW_MS);
  await wait(SETTLE_MS);
  const report = read() ?? { scene: scene.id, ready: false, drawn: false, errors: ["the page did not load"], unknown: [] };
  const bad = failed(report);
  caption.classList.toggle("bad", bad);
  if (bad) caption.append(` — ${[...report.errors, ...report.unknown, ...(report.ready ? [] : ["never ready"]), ...(report.drawn ? [] : ["nothing visible"])].join(" | ")}`);
  return report;
}

const failed = (r: VerifyReport) => !r.ready || !r.drawn || r.errors.length > 0 || r.unknown.length > 0;

async function run() {
  const reports: VerifyReport[] = [];
  const queue = [...scenes];
  await Promise.all(
    Array.from({ length: LANES }, async () => {
      for (let s = queue.shift(); s; s = queue.shift()) reports.push(await open(s));
    }),
  );
  const bad = reports.filter(failed);
  summary.textContent = `${reports.length - bad.length} of ${reports.length} scenes OK`;
  summary.classList.toggle("bad", bad.length > 0);
  return { ok: bad.length === 0, total: reports.length, failed: bad };
}

/** `await window.verifyResult` from the console gives the whole summary. */
(window as unknown as { verifyResult: ReturnType<typeof run> }).verifyResult = run();
