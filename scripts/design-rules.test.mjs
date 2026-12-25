// Owner rules checked in the stylesheets: neutral gray surfaces, no brown,
// amber only as a small accent. (The timer's status dot is checked in
// src/dictation/Timer.test.tsx.)

import { readdirSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const css = (path) => readFileSync(resolve(root, path), "utf8");

const sheets = readdirSync(resolve(root, "src"), { recursive: true })
  .map((path) => `src/${String(path).replaceAll("\\", "/")}`)
  .filter((path) => path.endsWith(".css"));

/** Every innermost rule of every stylesheet; at-rule wrappers fall away. */
const rules = sheets.flatMap((path) =>
  [...css(path).replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, selector, body]) => ({
    path,
    selector: selector.trim(),
    decls: body
      .split(";")
      .filter((d) => d.includes(":"))
      .map((d) => [d.slice(0, d.indexOf(":")).trim(), d.slice(d.indexOf(":") + 1).trim()]),
  })),
);

describe("capture dim", () => {
  // It covers everything outside the selection, so it must not tint the screenshot warm.
  it("is a neutral gray, not a warm tint", () => {
    const scrims = [...css("src/capture/capture.css").matchAll(/--cap-scrim[\w-]*:\s*rgba\((\d+),\s*(\d+),\s*(\d+)/g)];
    expect(scrims.length).toBe(3);
    for (const [, r, g, b] of scrims) {
      const c = [Number(r), Number(g), Number(b)];
      expect(Math.max(...c) - Math.min(...c)).toBeLessThanOrEqual(2);
    }
  });
});

describe("onboarding skip note", () => {
  it("fills with the neutral well, amber only on its hairline", () => {
    const rule = css("src/onboarding/onboarding.css").match(/\.ob-note\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(rule.match(/background:\s*([^;]+);/)?.[1].trim()).toBe("var(--well)");
  });
});

describe("no status dots", () => {
  // Round and filled, under a name that says it reports a state.
  const STATUS = /\.[\w-]*(?:__|-)(?:dot|live|led)(?![\w-])/g;
  const ALLOWED = [
    // A lamp with the state's icon inside it, not a bare dot.
    ".ctf-pill__dot",
    // Not state: the stroke width sample and the pager's position.
    ".cap-stroke-dot",
    ".wn-dot",
  ];

  it("has no round filled status element in any stylesheet", () => {
    const seen = new Map();
    for (const { path, selector, decls } of rules) {
      for (const part of selector.split(",")) {
        // The element the rule paints: the last compound of the selector.
        const subject = part.trim().split(/[\s>+~]+/).pop();
        for (const [name] of subject.matchAll(STATUS)) {
          const key = `${path} ${name}`;
          const at = seen.get(key) ?? { name, round: false, filled: false };
          for (const [prop, value] of decls) {
            if (prop === "border-radius" && /^(50%|9{2,}px)/.test(value)) at.round = true;
            if (/^background(-color|-image)?$/.test(prop) && !/^(none|transparent)\b/.test(value)) at.filled = true;
          }
          seen.set(key, at);
        }
      }
    }
    const dots = [...seen].filter(([, e]) => e.round && e.filled && !ALLOWED.includes(e.name)).map(([key]) => key);
    expect(dots).toEqual([]);
  });
});

describe("dark surfaces", () => {
  const SURFACE = /^(background(-color|-image)?|--(bg|surface|panel|key|well|raised|popup|glass)[\w-]*)$/;
  /** Real accents that are dark on purpose: the red key in the dark. */
  const ACCENTS = [
    "#7a3a32", // the record lamp, disabled
    "#4a2420",
    "rgba(42,13,8", // the ink wells cut into the red stop key
    "rgba(110,80,30", // ruled lines on the realistic folder's cream paper
  ];
  // TEMPORARY: the clipboard's video badge is fixed apart.
  const PENDING = [
    "rgba(29,24,20", // delete with .cb-tile__badge (clipboard/panel.css)
  ];

  /** The colours written out in a value, with their channels. */
  const colours = (value) => [
    ...[...value.matchAll(/#([0-9a-f]{6}|[0-9a-f]{3})(?:[0-9a-f]{2})?\b/gi)].map(([text, hex]) => {
      const six = hex.length === 3 ? [...hex].map((c) => c + c).join("") : hex;
      return { text: text.toLowerCase(), rgb: [0, 2, 4].map((i) => parseInt(six.slice(i, i + 2), 16)) };
    }),
    ...[...value.matchAll(/rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)/g)].map(([, ...rgb]) => ({
      text: `rgba(${rgb.slice(0, 3).join(",")}`,
      rgb: rgb.slice(0, 3).map(Number),
    })),
  ];

  it("tints no dark background warm", () => {
    const warm = rules.flatMap(({ path, selector, decls }) =>
      decls
        .filter(([prop]) => SURFACE.test(prop))
        .flatMap(([, value]) => colours(value))
        // Dark, and red clearly above blue; black is no tint (shadows of light).
        .filter(({ rgb: [r, g, b] }) => Math.max(r, g, b) < 128 && r - b >= 5)
        .filter(({ text }) => !ACCENTS.includes(text) && !PENDING.includes(text))
        .map(({ text }) => `${path} ${selector} ${text}`),
    );
    expect(warm).toEqual([]);
  });
});

describe("recording pens", () => {
  it("reach 24 px without growing", () => {
    const decl = (selector) => Object.fromEntries(rules.find((r) => r.path === "src/recbar/recbar.css" && r.selector === selector)?.decls ?? []);
    expect(decl(".rb__pen")).toMatchObject({ position: "relative", width: "16px", height: "16px" });
    expect(decl(".rb__pen::after")).toMatchObject({ position: "absolute", inset: "-4px" });
  });
});

describe("tray", () => {
  const tray = rules.filter((r) => r.path === "src/tray/tray.css");

  it("styles the big keys in one layer", () => {
    // The media queries at the end of the file restate some on purpose.
    const top = css("src/tray/tray.css").split("@media")[0];
    for (const selector of [".tray__big", ".tray-big", ".tray-big.is-active", ".tray-big__icon", ".tray-big__label", ".tray-big .ct-keycaps"]) {
      expect(top.split(/\r?\n/).filter((line) => line === `${selector} {`).length, selector).toBe(1);
    }
  });

  it("writes the state word in the accent ink of the ground it sits on", () => {
    const state = tray.find((r) => r.selector === '.tray__state:is([data-label="recording"], [data-label="paused"], [data-label="transcribing"])');
    expect(Object.fromEntries(state.decls).color).toBe("var(--accent-text)");
  });
});

describe("large glows", () => {
  // A blurred shadow that changes repaints its whole box every frame; a
  // finished glow fading on its own layer does not.
  const of = (path, selector) => Object.fromEntries(rules.find((r) => r.path === path && r.selector === selector)?.decls ?? []);

  it("fades the recording frame's drawing light instead of animating it", () => {
    const sheet = "src/recframe/frame.css";
    expect(of(sheet, ".rf-border").transition).toBeUndefined();
    expect(of(sheet, ".rf-border::before,\n.rf-border::after").transition).toBe("opacity 0.3s ease");
  });

  it("lights the ready badge by opacity", () => {
    expect(css("src/onboarding/onboarding.css")).toMatch(/@keyframes ob-lamp-light \{\s*from \{\s*opacity: 0;\s*\}/);
  });
});
