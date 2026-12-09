import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

// Windows runners default to pwsh, which only fails a step on the LAST
// command's exit code: a failing `npm test` followed by a passing
// `cargo test` would go green. Every job runs its steps in bash (-e).
it.each(["build", "release"])("%s.yml runs every step in bash", (name) => {
  const text = readFileSync(`.github/workflows/${name}.yml`, "utf8").replace(/\r/g, "");
  expect(text).toMatch(/\n {4}defaults:\n {6}run:\n {8}shell: bash\n/);
});

it("release.yml fetches the annotated tag before reading its message", () => {
  const text = readFileSync(".github/workflows/release.yml", "utf8");
  const fetch = text.indexOf("git fetch --force origin");
  const read = text.indexOf("git tag -l --format='%(contents)'");
  expect(fetch).toBeGreaterThan(-1);
  expect(fetch).toBeLessThan(read);
});
