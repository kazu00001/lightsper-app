import { describe, expect, it } from "vitest";
import { formatTime, setHandle, xToTime } from "./timeline";

describe("setHandle", () => {
  const r = { start: 2, end: 8 };

  it("moves the chosen handle", () => {
    expect(setHandle(r, "start", 3, 10)).toEqual({ start: 3, end: 8 });
    expect(setHandle(r, "end", 9.5, 10)).toEqual({ start: 2, end: 9.5 });
  });

  it("clamps to the file and keeps a minimum length", () => {
    expect(setHandle(r, "start", -4, 10)).toEqual({ start: 0, end: 8 });
    expect(setHandle(r, "end", 40, 10)).toEqual({ start: 2, end: 10 });
    expect(setHandle(r, "start", 7.9, 10)).toEqual({ start: 7.5, end: 8 });
    expect(setHandle(r, "end", 1, 10)).toEqual({ start: 2, end: 2.5 });
  });

  it("ignores NaN", () => {
    expect(setHandle(r, "start", Number.NaN, 10)).toEqual(r);
  });
});

describe("xToTime", () => {
  it("maps and clamps", () => {
    expect(xToTime(50, 200, 10)).toBe(2.5);
    expect(xToTime(-5, 200, 10)).toBe(0);
    expect(xToTime(999, 200, 10)).toBe(10);
    expect(xToTime(10, 0, 10)).toBe(0);
  });
});

describe("formatTime", () => {
  it("shows tenths", () => {
    expect(formatTime(7.44)).toBe("0:07.4");
    expect(formatTime(724)).toBe("12:04.0");
    expect(formatTime(3723.5)).toBe("1:02:03.5");
    expect(formatTime(-1)).toBe("0:00.0");
  });
});
