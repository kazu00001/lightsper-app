import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

// Window label used by each frontend folder that is its own window.
const LABELS = {
  onboarding: "onboarding",
  recorder: "recorder",
  settings: "settings",
  shelf: "shelf",
  dictation: "dictation",
  trimmer: "trimmer-*",
};

const walk = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)],
  );

it("every window that uses a drag region may start dragging", () => {
  const chrome = JSON.parse(readFileSync("src-tauri/capabilities/window-chrome.json", "utf8"));
  for (const [dir, label] of Object.entries(LABELS)) {
    const usesDrag = walk(join("src", dir))
      .filter((f) => f.endsWith(".tsx") && !f.includes(".test."))
      .some((f) => readFileSync(f, "utf8").includes("data-tauri-drag-region"));
    if (usesDrag) expect(chrome.windows, dir).toContain(label);
  }
});
