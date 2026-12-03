// Publish a Lightsper version to the public update feed.
//
//   npm run release -- 0.2.0 "What changed, in one or two lines"
//
// 1. Sets the version in package.json, src-tauri/Cargo.toml and tauri.conf.json.
// 2. Builds the signed NSIS installer (key: ~/.tauri/captiontool.key).
// 3. Writes latest.json and uploads installer, signature and latest.json as a
//    GitHub release in the public releases repo, plus a copy of the installer
//    under a fixed name so the README's download button always works. Installed apps find it on
//    their next check (when opened and every 5 minutes).
// 4. Commits the version bump and tags it in the code repo (not pushed).

import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const RELEASES_REPO = "kazu00001/lightsper";
const KEY_FILE = join(homedir(), ".tauri", "captiontool.key");
const TARGET_DIR = process.env.CARGO_TARGET_DIR || "src-tauri/target";

const [version, notes = ""] = process.argv.slice(2);
if (!/^\d+\.\d+\.\d+$/.test(version ?? "")) {
  console.error('Usage: npm run release -- <x.y.z> "release notes"');
  process.exit(1);
}
if (!existsSync(KEY_FILE)) {
  console.error(`Signing key not found: ${KEY_FILE}`);
  process.exit(1);
}

// Only npx needs a shell on Windows (it is a .cmd); its args have no spaces.
// gh and git run directly so notes with spaces stay one argument.
const run = (cmd, args, env) =>
  execFileSync(cmd, args, { stdio: "inherit", shell: cmd === "npx" && process.platform === "win32", env: { ...process.env, ...env } });

// 1. Version everywhere.
const pkg = JSON.parse(readFileSync("package.json", "utf8"));
pkg.version = version;
writeFileSync("package.json", JSON.stringify(pkg, null, 2) + "\n");
const conf = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
conf.version = version;
writeFileSync("src-tauri/tauri.conf.json", JSON.stringify(conf, null, 2) + "\n");
const cargo = readFileSync("src-tauri/Cargo.toml", "utf8").replace(/^version = ".*"$/m, `version = "${version}"`);
writeFileSync("src-tauri/Cargo.toml", cargo);

// 2. Signed installer.
run("npx", ["tauri", "build"], {
  TAURI_SIGNING_PRIVATE_KEY: readFileSync(KEY_FILE, "utf8"),
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "",
});
const nsisDir = join(TARGET_DIR, "release", "bundle", "nsis");
const exeName = `${conf.productName}_${version}_x64-setup.exe`;
const exe = join(nsisDir, exeName);
const sig = `${exe}.sig`;
if (!existsSync(exe) || !existsSync(sig)) {
  console.error(`Installer or signature missing in ${nsisDir}`);
  process.exit(1);
}

// 3. Feed + GitHub release.
const tag = `v${version}`;
const latest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature: readFileSync(sig, "utf8").trim(),
      url: `https://github.com/${RELEASES_REPO}/releases/download/${tag}/${exeName}`,
    },
  },
};
const latestPath = join(nsisDir, "latest.json");
writeFileSync(latestPath, JSON.stringify(latest, null, 2) + "\n");
// Fixed-name copy: releases/latest/download/<productName>-setup.exe.
const stable = join(nsisDir, `${conf.productName}-setup.exe`);
copyFileSync(exe, stable);
const title = `${conf.productName} ${version}`;
// SignPath Foundation requires this credit on the download page.
const signingCredit =
  "Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).";
const releaseNotes = `${notes || title}\n\n---\n${signingCredit}`;
run("gh", ["release", "create", tag, exe, sig, stable, latestPath, "--repo", RELEASES_REPO, "--title", title, "--notes", releaseNotes]);

// 4. Record the bump in the code repo.
run("git", ["add", "package.json", "src-tauri/Cargo.toml", "src-tauri/Cargo.lock", "src-tauri/tauri.conf.json"]);
run("git", ["commit", "-m", `chore(release): ${tag}`]);
run("git", ["tag", tag]);
console.log(`\nPublished ${tag}. Push the code with: git push --follow-tags`);
