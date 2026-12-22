import { describe, expect, it } from "vitest";
import { screenChoices, type Screen } from "./screens";

const s = (index: number, x: number, y: number, width = 1920, height = 1080): Screen => ({ index, name: `M${index}`, primary: index === 0, x, y, width, height });

describe("screenChoices", () => {
  it("calls the only screen the whole screen", () => {
    expect(screenChoices([s(0, 0, 0)], 0).map((c) => [c.label, c.side])).toEqual([["Toda la pantalla", null]]);
  });

  it("knows the four sides, also when the screens are not lined up", () => {
    const side = (x: number, y: number) => screenChoices([s(0, 0, 0), s(1, x, y)], 0)[1].side;
    expect(side(-1920, 237)).toBe("left");
    expect(side(1920, -300)).toBe("right");
    expect(side(200, -1080)).toBe("up");
    expect(side(-200, 1080)).toBe("down");
  });

  it("names the others by their model when there are several, left to right", () => {
    const c = screenChoices([s(0, 0, 0), s(1, 1920, 0), s(2, -1920, 0)], 0);
    expect(c.map((x) => x.label)).toEqual(["Esta pantalla", "M2", "M1"]);
  });
});
