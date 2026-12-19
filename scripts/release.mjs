// Publish a Lightsper version to the public update feed (local flow; the CI
// flow in .github/workflows/release.yml is preferred, see docs/releasing.md).
//
//   npm run release -- 0.2.0 "What changed, in one or two lines" [--promote] [--push] [--skip-checks]
//
// 1. Preflight, before any file changes: on main, clean tree, gh auth, tag free, key
//    present, version higher, tests + typecheck pass (--skip-checks skips the last).
// 2. Sets the version in package.json, src-tauri/Cargo.toml and tauri.conf.json.
// 3. Builds the installer WITHOUT the signing key, then signs it in a separate step.
// 4. Commits the bump and tags it locally (before anything is published).
// 5. Uploads installer, signature and latest.json as a DRAFT release in the public
//    releases repo and checks the assets. --promote then publishes it; otherwise
//    the promote command is printed. Drafts are invisible to installed apps.
// 6. The code repo's tag is pushed only with --push; otherwise the command is printed.

import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, join } from "node:path";
import { buildFeed, changelogEntry, missingAssets, needsShell, notesFromEntry, parseArgs, preflightProblems, stampChangelogDate, targetDirFromMetadata } from "./release-lib.mjs";

const RELEASES_REPO = "kazu00001/lightsper";
const KEY_FILE = process.env.TAURI_SIGNING_PRIVATE_KEY_PATH || join(homedir(), ".tauri", "captiontool.key");

const args = parseArgs(process.argv.slice(2));
if (!args.versionOk || args.unknown.length) {
  console.error('Usage: npm run release -- <x.y.z> ["release notes"] [--promote] [--push] [--skip-checks]');
  console.error("Notes default to the version's cards in src/whatsnew/changelog.json (new features only), or \"Correcciones y mejoras.\" without cards.");
  if (args.unknown.length) console.error(`Unknown flags: ${args.unknown.join(", ")}`);
  process.exit(1);
}
const { version } = args;
const tag = `v${version}`;
// The "what's new" cards of this version (new features only; a version with
// only fixes has none) and the default notes.
const CHANGELOG = "src/whatsnew/changelog.json";
const changelogText = readFileSync(CHANGELOG, "utf8");
const entry = changelogEntry(changelogText, version);

const run = (cmd, a, env, cwd) =>
  execFileSync(cmd, a, { stdio: "inherit", shell: needsShell(cmd, process.platform), env: { ...process.env, ...env }, cwd });
const out = (cmd, a, cwd) => execFileSync(cmd, a, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], cwd });
// Cargo reads .cargo/config.toml from the working directory up, not from the
// manifest's folder: run it inside src-tauri so its target-dir applies, as it
// does for `tauri build`.
const CARGO_CWD = "src-tauri";
const succeeds = (cmd, a) => {
  try {
    out(cmd, a);
    return true;
  } catch {
    return false;
  }
};

// 1. Preflight.
const pkg = JSON.parse(readFileSync("package.json", "utf8"));
const problems = preflightProblems({
  version,
  currentVersion: pkg.version,
  branch: out("git", ["branch", "--show-current"]).trim(),
  porcelain: out("git", ["status", "--porcelain"]),
  ghAuthOk: succeeds("gh", ["auth", "status"]),
  tagExists: out("git", ["tag", "--list", tag]).trim() !== "",
  remoteTagExists: succeeds("gh", ["release", "view", tag, "--repo", RELEASES_REPO]),
  keyExists: existsSync(KEY_FILE),
  changelogEntry: entry,
});
if (problems.length) {
  console.error("Release preflight failed:\n- " + problems.join("\n- "));
  process.exit(1);
}
const notes = args.notes || notesFromEntry(entry);
if (!args.skipChecks) {
  run("npm", ["run", "typecheck"]);
  run("npm", ["test"]);
  run("cargo", ["test"], undefined, CARGO_CWD);
}
// Where cargo really builds (src-tauri/.cargo/config.toml or CARGO_TARGET_DIR).
const targetDir = targetDirFromMetadata(out("cargo", ["metadata", "--format-version", "1", "--no-deps"], CARGO_CWD));

const FILES = ["package.json", "src-tauri/Cargo.toml", "src-tauri/Cargo.lock", "src-tauri/tauri.conf.json", CHANGELOG];
const originals = Object.fromEntries(FILES.filter(existsSync).map((f) => [f, readFileSync(f, "utf8")]));
const restore = () => {
  for (const [f, c] of Object.entries(originals)) writeFileSync(f, c);
};

let exe, sig, nsisDir, stable, latestPath, productName;
try {
  // 2. Version everywhere.
  pkg.version = version;
  writeFileSync("package.json", JSON.stringify(pkg, null, 2) + "\n");
  const conf = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
  conf.version = version;
  productName = conf.productName;
  writeFileSync("src-tauri/tauri.conf.json", JSON.stringify(conf, null, 2) + "\n");
  writeFileSync("src-tauri/Cargo.toml", readFileSync("src-tauri/Cargo.toml", "utf8").replace(/^version = ".*"$/m, `version = "${version}"`));
  // The cards show the day this version shipped (local date).
  const today = new Date();
  const ymd = [today.getFullYear(), today.getMonth() + 1, today.getDate()].map((n) => String(n).padStart(2, "0")).join("-");
  writeFileSync(CHANGELOG, stampChangelogDate(changelogText, version, ymd));

  // 3. Build without the key (npm packages and build scripts never see it), then sign.
  const noUpdaterCfg = join(tmpdir(), `lightsper-release-${process.pid}.json`);
  writeFileSync(noUpdaterCfg, JSON.stringify({ bundle: { createUpdaterArtifacts: false } }));
  run("npx", ["tauri", "build", "--config", noUpdaterCfg], { TAURI_SIGNING_PRIVATE_KEY: "", TAURI_SIGNING_PRIVATE_KEY_PATH: "" });
  nsisDir = join(targetDir, "release", "bundle", "nsis");
  const exeName = `${productName}_${version}_x64-setup.exe`;
  exe = join(nsisDir, exeName);
  if (!existsSync(exe)) throw new Error(`Installer missing in ${nsisDir}`);
  // The key password (if any) comes from TAURI_SIGNING_PRIVATE_KEY_PASSWORD in the environment.
  run("npx", ["tauri", "signer", "sign", "--private-key-path", KEY_FILE, exe]);
  sig = `${exe}.sig`;
  if (!existsSync(sig)) throw new Error(`Signature missing: ${sig}`);

  const feed = buildFeed({ version, notes, signature: readFileSync(sig, "utf8"), repo: RELEASES_REPO, tag, exeName });
  latestPath = join(nsisDir, "latest.json");
  writeFileSync(latestPath, JSON.stringify(feed, null, 2) + "\n");
  // Fixed-name copy: releases/latest/download/<productName>-setup.exe.
  stable = join(nsisDir, `${productName}-setup.exe`);
  copyFileSync(exe, stable);
} catch (e) {
  restore();
  console.error(`Build failed, version files restored: ${e.message}`);
  process.exit(1);
}

// 4. Commit + tag before publishing anything.
const title0 = `Lightsper ${version}`;
run("git", ["add", ...FILES.filter(existsSync)]);
run("git", ["commit", "-m", `chore(release): ${tag}`]);
run("git", ["tag", "-a", tag, "-m", notes || title0]);

// 5. Draft release, check, promote.
const title = `${productName} ${version}`;
// SignPath Foundation requires this credit on the download page.
const signingCredit =
  "Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).";
const releaseNotes = `${notes || title}\n\n---\n${signingCredit}`;
run("gh", ["release", "create", tag, exe, sig, stable, latestPath, "--repo", RELEASES_REPO, "--title", title, "--notes", releaseNotes, "--draft"]);
const names = JSON.parse(out("gh", ["release", "view", tag, "--repo", RELEASES_REPO, "--json", "assets"])).assets.map((a) => a.name);
const expected = [exe, sig, stable, latestPath].map((p) => basename(p));
const missing = missingAssets(names, expected);
if (missing.length) {
  console.error(`Draft ${tag} is missing assets: ${missing.join(", ")}. Not promoting; fix or delete the draft.`);
  process.exit(1);
}
const promote = ["release", "edit", tag, "--repo", RELEASES_REPO, "--draft=false"];
if (args.promote) {
  run("gh", promote);
  console.log(`\nPublished ${tag}.`);
} else {
  console.log(`\nDraft ${tag} is ready and invisible to installed apps. Publish with:\n  gh ${promote.join(" ")}`);
}

// 6. Code repo tag.
if (args.push) run("git", ["push", "--follow-tags"]);
else console.log("Push the code with: git push --follow-tags");
