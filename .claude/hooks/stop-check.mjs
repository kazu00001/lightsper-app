// Stop hook for lightsper-app: Claude can't end its turn while the checks fail.
// Runs only when code changed since the last passing check, and only the
// checks for the side that changed (TypeScript and/or Rust).
// Exit 0 lets Claude stop; exit 2 sends stderr back to Claude to keep working.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

let input = {};
try { input = JSON.parse(readFileSync(0, "utf8") || "{}"); } catch { /* no input */ }
const root = process.env.CLAUDE_PROJECT_DIR || input.cwd || process.cwd();
const stateFile = join(root, ".claude", ".stop-check.json");

const run = (cmd, cwd = root) => spawnSync(cmd, { cwd, shell: true, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
const git = (args) => {
  const r = run(`git ${args}`);
  return r.status === 0 ? r.stdout : null;
};

const head = git("rev-parse HEAD")?.trim();
if (!head) process.exit(0); // not a git checkout: nothing to check

const dirty = git("status --porcelain") ?? "";
const fingerprint = createHash("sha1")
  .update(head)
  .update(git("diff HEAD") ?? "")
  .update(git("ls-files --others --exclude-standard") ?? "")
  .digest("hex");

const state = existsSync(stateFile) ? JSON.parse(readFileSync(stateFile, "utf8")) : null;
if (state?.fingerprint === fingerprint) process.exit(0); // nothing new since the last pass

const changed = new Set(
  dirty.split("\n").filter(Boolean).map((l) => l.slice(3).split(" -> ").pop().replace(/^"|"$/g, "")),
);
if (state?.head && state.head !== head) {
  for (const f of (git(`diff --name-only ${state.head} ${head}`) ?? "").split("\n").filter(Boolean)) changed.add(f);
}

const files = [...changed];
const rust = files.some((f) => f.startsWith("src-tauri/") && !f.startsWith("src-tauri/target/"));
const ts = files.some((f) =>
  /^(src|scripts)\//.test(f) || /^(package\.json|package-lock\.json|tsconfig\.json|vite\.config\.ts|vitest\.config\.ts)$/.test(f),
);

const save = () => writeFileSync(stateFile, JSON.stringify({ head, fingerprint, at: new Date().toISOString() }, null, 2));
if (!rust && !ts) { save(); process.exit(0); } // only docs or task logs changed

const checks = [];
if (ts) checks.push("npm run typecheck", "npx vitest run");
// Cargo reads .cargo/config.toml from its working directory up: run it inside
// src-tauri so the short target-dir applies (the repo path is too long for MSVC).
if (rust) checks.push({ cmd: "cargo test --lib", cwd: join(root, "src-tauri") });

for (const check of checks) {
  const { cmd, cwd } = typeof check === "string" ? { cmd: check, cwd: root } : check;
  const r = run(cmd, cwd);
  if (r.status !== 0) {
    const out = `${r.stdout ?? ""}\n${r.stderr ?? ""}`.trim().split("\n").slice(-60).join("\n");
    process.stderr.write(`Check failed: ${cmd}\n\n${out}\n\nFix it and run the check again before you finish.\n`);
    process.exit(2);
  }
}

save();
process.exit(0);
