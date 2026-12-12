import { describe, expect, it } from "vitest";
import { appendPage } from "./historyList";

const t = (id: string) => ({ id });

describe("appendPage", () => {
  it("replaces the list on the first page", () => {
    expect(appendPage([t("a")], [t("b")], 0)).toEqual([t("b")]);
  });

  it("appends later pages without repeating rows that shifted in", () => {
    // A new dictation arrived, so the next page starts with a row already shown.
    expect(appendPage([t("a"), t("b")], [t("b"), t("c")], 2)).toEqual([t("a"), t("b"), t("c")]);
  });
});

describe("history grouped by day", () => {
  const now = new Date(2026, 11, 11, 15, 0).getTime(); // Friday 11 Dec 2026
  const at = (d: number, h = 10, m = 2026) => new Date(m, 11, d, h).getTime();

  it("names the day the way people say it", async () => {
    const { dayLabel } = await import("./historyList");
    expect(dayLabel(at(11), now)).toBe("Hoy");
    expect(dayLabel(at(10), now)).toBe("Ayer");
    expect(dayLabel(at(8), now)).toBe("Martes");
    expect(dayLabel(at(1), now)).toBe("1 de diciembre");
    expect(dayLabel(new Date(2025, 11, 30).getTime(), now)).toBe("30 de diciembre de 2025");
  });

  it("keeps the order and puts each item under its day", async () => {
    const { groupByDay } = await import("./historyList");
    const items = [
      { id: "a", createdAt: at(11, 14) },
      { id: "b", createdAt: at(11, 9) },
      { id: "c", createdAt: at(10, 20) },
      { id: "d", createdAt: at(1) },
    ];
    expect(groupByDay(items, now).map((g) => [g.label, g.items.map((i) => i.id)])).toEqual([
      ["Hoy", ["a", "b"]],
      ["Ayer", ["c"]],
      ["1 de diciembre", ["d"]],
    ]);
  });
});
