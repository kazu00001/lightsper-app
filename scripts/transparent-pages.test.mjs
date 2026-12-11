// A transparent window (tray, toast, dictation, capture, recording bar and
// frame) must be transparent from its first styled paint. base.css gives
// <body> the opaque ground, and the page script that used to add the
// `transparent` class runs after that paint: after a reload, or when a window
// shows early, the user saw an opaque rectangle. So the class is in the HTML.

import { readFileSync, readdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const pages = readdirSync(root).filter((f) => f.endsWith(".html"));

function entryOf(html) {
  const src = /<script[^>]*src="\/?([^"]+)"/.exec(html)?.[1];
  if (!src) throw new Error("page without an entry script");
  return readFileSync(resolve(root, src), "utf8");
}

describe("page backgrounds", () => {
  it("finds every window page", () => {
    expect(pages.length).toBeGreaterThanOrEqual(12);
  });

  it.each(pages)("%s is transparent in its HTML exactly when its window is", (page) => {
    const html = readFileSync(resolve(root, page), "utf8");
    const mountsTransparent = /transparent:\s*true/.test(entryOf(html));
    const bodyTransparent = /<body[^>]*class="[^"]*\btransparent\b/.test(html);
    expect(bodyTransparent).toBe(mountsTransparent);
  });
});
