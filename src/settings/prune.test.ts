import { describe, expect, it } from "vitest";
import { pruneWarning } from "./prune";

describe("pruneWarning", () => {
  it("says nothing when no item would go", () => {
    expect(pruneWarning(0)).toBeNull();
  });

  it("counts the items that would be deleted", () => {
    expect(pruneWarning(1)).toBe("Este cambio borra 1 elemento del historial ahora mismo. Lo fijado se queda.");
    expect(pruneWarning(1200)).toBe("Este cambio borra 1.200 elementos del historial ahora mismo. Lo fijado se queda.");
  });
});
