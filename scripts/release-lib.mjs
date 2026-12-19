// Pure helpers for scripts/release.mjs (unit-tested in release-lib.test.mjs).

/** Files `release.mjs` may find modified before it starts (tooling caches). */
export const ALLOWED_DIRTY = [/^\.atl\//];

/** npm and npx are .cmd shims on Windows: they only start through a shell.
 * Their arguments here are paths without spaces and plain words. */
export function needsShell(cmd, platform) {
  return platform === "win32" && (cmd === "npm" || cmd === "npx");
}

/** Parse CLI args: `<x.y.z> [notes] [--promote] [--push] [--skip-checks]`. */
export function parseArgs(argv) {
  const flags = new Set();
  const positional = [];
  for (const a of argv) {
    if (a.startsWith("--")) flags.add(a.slice(2));
    else positional.push(a);
  }
  const known = new Set(["promote", "push", "skip-checks"]);
  const unknown = [...flags].filter((f) => !known.has(f));
  const [version, notes = ""] = positional;
  return {
    version,
    notes,
    promote: flags.has("promote"),
    push: flags.has("push"),
    skipChecks: flags.has("skip-checks"),
    unknown,
    versionOk: /^\d+\.\d+\.\d+$/.test(version ?? ""),
  };
}

/** Paths reported by `git status --porcelain` that are not allowed to be dirty. */
export function unexpectedDirtyFiles(porcelain) {
  return porcelain
    .split(/\r?\n/)
    .filter((l) => l.trim() !== "")
    .map((l) => l.slice(3).replace(/^"|"$/g, "").split(String.fromCharCode(92)).join("/"))
    .filter((f) => !ALLOWED_DIRTY.some((re) => re.test(f)));
}

/** Compare dotted versions: negative when a < b. */
export function compareVersions(a, b) {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);
  for (let i = 0; i < 3; i++) if (pa[i] !== pb[i]) return pa[i] - pb[i];
  return 0;
}

/**
 * Every reason the release must not start. `facts` are gathered by the caller:
 * { porcelain, ghAuthOk, tagExists, remoteTagExists, currentVersion, keyExists, version, changelogEntry }
 */
export function preflightProblems(facts) {
  const problems = [];
  if (facts.branch !== "main")
    problems.push(`Releases ship only from main, and you are ${facts.branch ? `on ${facts.branch}` : "not on any branch"}. Run \`git switch main\` first.`);
  const dirty = unexpectedDirtyFiles(facts.porcelain ?? "");
  if (dirty.length) problems.push(`Working tree is not clean: ${dirty.join(", ")}`);
  if (!facts.ghAuthOk) problems.push("`gh` is not authenticated (run `gh auth login`).");
  if (facts.tagExists) problems.push(`Tag v${facts.version} already exists locally.`);
  if (facts.remoteTagExists) problems.push(`Release v${facts.version} already exists in the releases repo.`);
  if (facts.currentVersion && compareVersions(facts.version, facts.currentVersion) <= 0)
    problems.push(`Version ${facts.version} must be higher than the current ${facts.currentVersion}.`);
  if (!facts.keyExists) problems.push("Signing key file not found.");
  // Cards are for new features only: a version with only fixes has no entry.
  if (facts.changelogEntry && !facts.changelogEntry.items?.length)
    problems.push(`src/whatsnew/changelog.json: the entry for v${facts.version} has no cards. Remove it if this version only has fixes.`);
  return problems;
}

/** The entry of `version` in changelog.json (text or parsed), or null. */
export function changelogEntry(changelog, version) {
  const data = typeof changelog === "string" ? JSON.parse(changelog) : changelog;
  return data.releases?.find((r) => r.version === version) ?? null;
}

/** Release notes (git tag, GitHub, latest.json): one "- Title: body" line per card. */
export function notesFromEntry(entry) {
  if (!entry) return "Correcciones y mejoras.";
  return entry.items.map((i) => `- ${i.title}: ${i.body}`).join("\n");
}

/** Set the date of `version`'s entry, editing only that line of the file. */
export function stampChangelogDate(text, version, date) {
  const esc = version.replace(/\./g, "\\.");
  const re = new RegExp(`("version":\\s*"${esc}",\\s*"date":\\s*")[^"]*(")`);
  // A version with only fixes has no entry: nothing to stamp.
  if (!re.test(text)) return text;
  return text.replace(re, `$1${date}$2`);
}

/** `target_directory` from `cargo metadata --format-version 1 --no-deps` output. */
export function targetDirFromMetadata(json) {
  const dir = JSON.parse(json).target_directory;
  if (typeof dir !== "string" || dir === "") throw new Error("cargo metadata returned no target_directory");
  return dir;
}

/** The updater feed (latest.json) for one Windows installer. */
export function buildFeed({ version, notes, signature, repo, tag, exeName, now = new Date() }) {
  return {
    version,
    notes,
    pub_date: now.toISOString(),
    platforms: {
      "windows-x86_64": {
        signature: signature.trim(),
        url: `https://github.com/${repo}/releases/download/${tag}/${exeName}`,
      },
    },
  };
}

/** Asset names a release must have before it is promoted. */
export function missingAssets(assetNames, expected) {
  return expected.filter((n) => !assetNames.includes(n));
}
