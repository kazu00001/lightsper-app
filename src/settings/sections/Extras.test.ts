// The Espera picker always shows the stored delay.

import { describe, expect, it } from "vitest";
import { delayOptions } from "./Extras";

describe("delayOptions", () => {
  it("offers 3, 5 and 10 seconds for a standard delay", () => {
    expect(delayOptions(5).map((o) => o.value)).toEqual(["3", "5", "10"]);
    expect(delayOptions(5)[0].label).toBe("3 segundos");
  });

  it("adds a stored delay outside the standard ones, in order", () => {
    expect(delayOptions(7)).toEqual([
      { value: "3", label: "3 segundos" },
      { value: "5", label: "5 segundos" },
      { value: "7", label: "7 segundos" },
      { value: "10", label: "10 segundos" },
    ]);
    expect(delayOptions(1)[0]).toEqual({ value: "1", label: "1 segundo" });
  });
});
