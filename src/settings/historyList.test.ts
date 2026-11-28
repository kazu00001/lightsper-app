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
