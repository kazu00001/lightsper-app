// Optional click rings (S12): which view the recframe page shows, where a
// ring goes and how many stay.

import { describe, expect, it } from "vitest";
import { addRing, MAX_RINGS, pageView, RING_MS, ringAt, type Ring } from "./rings";

describe("recframe page view", () => {
  it("is the recording frame, as before, without the clicks flag", () => {
    expect(pageView("")).toBe("frame");
    expect(pageView("?x=1")).toBe("frame");
  });

  it("is the click-ring overlay with ?clicks", () => {
    expect(pageView("?clicks=1")).toBe("clicks");
  });
});

describe("click rings", () => {
  it("sit where the press landed, in CSS px, also at a fractional text size", () => {
    const r = ringAt({ x: 220, y: 110 }, 1.1, 7, 1000);
    expect([r.id, r.at]).toEqual([7, 1000]);
    expect(r.x).toBeCloseTo(200, 6);
    expect(r.y).toBeCloseTo(100, 6);
    expect(ringAt({ x: 50, y: 30 }, 0, 1, 0)).toEqual({ id: 1, x: 50, y: 30, at: 0 });
  });

  it("drop rings older than one animation and keep at most a few", () => {
    const old: Ring = { id: 1, x: 0, y: 0, at: 0 };
    const fresh: Ring = { id: 2, x: 0, y: 0, at: RING_MS };
    expect(addRing([old], fresh).map((r) => r.id)).toEqual([2]);
    let list: Ring[] = [];
    for (let i = 0; i < MAX_RINGS + 3; i++) list = addRing(list, { id: i, x: 0, y: 0, at: 10 + i });
    expect(list).toHaveLength(MAX_RINGS);
    expect(list[list.length - 1].id).toBe(MAX_RINGS + 2);
  });
});
