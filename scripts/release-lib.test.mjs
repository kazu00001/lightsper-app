import { describe, expect, it } from "vitest";
import { buildFeed, compareVersions, missingAssets, needsShell, parseArgs, preflightProblems, targetDirFromMetadata, unexpectedDirtyFiles } from "./release-lib.mjs";

const ok = { porcelain: "", ghAuthOk: true, tagExists: false, remoteTagExists: false, currentVersion: "0.1.7", keyExists: true, version: "0.2.0" };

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
    const p = preflightProblems({ ...ok, porcelain: " M a.ts", ghAuthOk: false, tagExists: true, remoteTagExists: true, keyExists: false });
    expect(p).toHaveLength(5);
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
