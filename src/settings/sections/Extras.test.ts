// The Espera picker always shows the stored delay.

import { describe, expect, it } from "vitest";
import { autoStopOptions, autoStopValue, delayOptions } from "./Extras";

describe("autoStopOptions", () => {
  it("offers No, then 1,5, 2, 3 and 5 seconds, with the stored number as the value", () => {
    expect(autoStopOptions()).toEqual([
      { value: "0", label: "No" },
      { value: "1.5", label: "1,5 segundos" },
      { value: "2", label: "2 segundos" },
      { value: "3", label: "3 segundos" },
      { value: "5", label: "5 segundos" },
    ]);
  });

  it("selects the entry of a stored number, and No for any other", () => {
    for (const n of [0, 1.5, 2, 3, 5]) expect(autoStopValue(n)).toBe(String(n));
    for (const n of [4, -2, 0.5, 10, Number.NaN]) expect(autoStopValue(n)).toBe("0");
    expect(autoStopValue(undefined as unknown as number)).toBe("0");
  });
});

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
