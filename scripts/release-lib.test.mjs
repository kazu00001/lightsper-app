import { describe, expect, it } from "vitest";
import { buildFeed, changelogEntry, compareVersions, missingAssets, needsShell, notesFromEntry, stampChangelogDate, parseArgs, preflightProblems, targetDirFromMetadata, unexpectedDirtyFiles } from "./release-lib.mjs";

const entry = { version: "0.2.0", date: "2026-12-01", items: [{ title: "Uno", body: "Primero." }] };
const ok = { porcelain: "", ghAuthOk: true, tagExists: false, remoteTagExists: false, currentVersion: "0.1.7", keyExists: true, version: "0.2.0", changelogEntry: entry, branch: "main" };

describe("parseArgs", () => {
  it("reads version, notes and flags", () => {
    const a = parseArgs(["0.2.0", "notes here", "--promote", "--push"]);
    expect(a).toMatchObject({ version: "0.2.0", notes: "notes here", promote: true, push: true, skipChecks: false, versionOk: true });
  });
  it("rejects a bad version and reports unknown flags", () => {
    expect(parseArgs(["v1"]).versionOk).toBe(false);
    expect(parseArgs(["0.2.0", "--force"]).unknown).toEqual(["force"]);
  });
  it("defaults to draft with no push", () => {
    const a = parseArgs(["0.2.0"]);
    expect(a.promote).toBe(false);
    expect(a.push).toBe(false);
  });
});

describe("unexpectedDirtyFiles", () => {
  it("ignores allowed tooling files", () => {
    expect(unexpectedDirtyFiles(" M .atl/skill-registry.md\n M src/a.ts\n?? new.txt\n")).toEqual(["src/a.ts", "new.txt"]);
  });
  it("is empty for a clean tree", () => {
    expect(unexpectedDirtyFiles("")).toEqual([]);
  });
});

describe("preflightProblems", () => {
  it("passes when everything is in order", () => {
    expect(preflightProblems(ok)).toEqual([]);
  });
  it("lists each problem", () => {
    const p = preflightProblems({ ...ok, porcelain: " M a.ts", ghAuthOk: false, tagExists: true, remoteTagExists: true, keyExists: false, changelogEntry: null });
    expect(p).toHaveLength(5);
  });
  it("refuses to release from any branch but main", () => {
    expect(preflightProblems({ ...ok, branch: "feat/improvement-sweep" })).toEqual([
      "Releases ship only from main, and you are on feat/improvement-sweep. Run `git switch main` first.",
    ]);
  });
  it("refuses to release from a detached HEAD", () => {
    expect(preflightProblems({ ...ok, branch: "" })).toEqual([
      "Releases ship only from main, and you are not on any branch. Run `git switch main` first.",
    ]);
  });
  it("requires a higher version", () => {
    expect(preflightProblems({ ...ok, version: "0.1.7" })).toHaveLength(1);
    expect(preflightProblems({ ...ok, version: "0.1.6" })).toHaveLength(1);
    expect(compareVersions("0.10.0", "0.9.9")).toBeGreaterThan(0);
  });
});

describe("targetDirFromMetadata", () => {
  it("reads target_directory", () => {
    expect(targetDirFromMetadata('{"target_directory":"C:/x/target","packages":[]}')).toBe("C:/x/target");
  });
  it("throws when missing", () => {
    expect(() => targetDirFromMetadata("{}")).toThrow();
  });
});

describe("buildFeed / missingAssets", () => {
  it("builds the windows entry with a trimmed signature", () => {
    const f = buildFeed({ version: "0.2.0", notes: "n", signature: "sig\n", repo: "o/r", tag: "v0.2.0", exeName: "L_0.2.0_x64-setup.exe", now: new Date(0) });
    expect(f.platforms["windows-x86_64"]).toEqual({ signature: "sig", url: "https://github.com/o/r/releases/download/v0.2.0/L_0.2.0_x64-setup.exe" });
    expect(f.pub_date).toBe("1970-01-01T00:00:00.000Z");
  });
  it("finds missing assets", () => {
    expect(missingAssets(["a", "b"], ["a", "c"])).toEqual(["c"]);
  });
});

describe("needsShell", () => {
  // npm and npx are .cmd shims on Windows: spawning them without a shell fails with ENOENT.
  it("runs npm and npx through a shell on Windows only", () => {
    expect(needsShell("npm", "win32")).toBe(true);
    expect(needsShell("npx", "win32")).toBe(true);
    expect(needsShell("git", "win32")).toBe(false);
    expect(needsShell("cargo", "win32")).toBe(false);
    expect(needsShell("npm", "linux")).toBe(false);
  });
});

const changelog = `{
  "releases": [
    {
      "version": "0.2.0",
      "date": "2026-12-01",
      "items": [
        { "title": "Uno", "body": "Primero." },
        { "title": "Dos", "body": "Segundo." }
      ]
    },
    {
      "version": "0.1.9",
      "date": "2026-11-20",
      "items": []
    }
  ],
  "welcome": []
}
`;

describe("changelog notes", () => {
  it("finds the entry of a version", () => {
    expect(changelogEntry(changelog, "0.2.0")?.items).toHaveLength(2);
    expect(changelogEntry(changelog, "9.9.9")).toBeNull();
  });

  it("allows a release with only fixes: no entry, no cards", () => {
    expect(preflightProblems({ ...ok, changelogEntry: null })).toEqual([]);
  });

  it("refuses an entry without cards: a version with only fixes has no entry", () => {
    expect(preflightProblems({ ...ok, changelogEntry: { ...entry, items: [] } })).toEqual([
      "src/whatsnew/changelog.json: the entry for v0.2.0 has no cards. Remove it if this version only has fixes.",
    ]);
  });

  it("writes one line per card", () => {
    expect(notesFromEntry(changelogEntry(changelog, "0.2.0"))).toBe("- Uno: Primero.\n- Dos: Segundo.");
  });

  it("says fixes and improvements when the version has no cards", () => {
    expect(notesFromEntry(null)).toBe("Correcciones y mejoras.");
  });

  it("leaves the changelog as it is when the version has no entry", () => {
    expect(stampChangelogDate(changelog, "9.9.9", "2026-12-24")).toBe(changelog);
  });

  it("stamps the release date on that entry only, keeping the layout", () => {
    const out = stampChangelogDate(changelog, "0.2.0", "2026-12-24");
    expect(changelogEntry(out, "0.2.0").date).toBe("2026-12-24");
    expect(changelogEntry(out, "0.1.9").date).toBe("2026-11-20");
    expect(out).toBe(changelog.replace('"date": "2026-12-01"', '"date": "2026-12-24"'));
  });
});
