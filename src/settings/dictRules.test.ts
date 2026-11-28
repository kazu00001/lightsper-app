import { describe, expect, it } from "vitest";
import { findDuplicate } from "./dictRules";

const rules = [
  { id: "a", from: "caption tul", to: "CaptionTool", enabled: true },
  { id: "b", from: "Guísper", to: "Whisper", enabled: true },
];

describe("findDuplicate", () => {
  it("matches ignoring case, accents and outer spaces", () => {
    expect(findDuplicate(rules, "  GUISPER ")?.id).toBe("b");
    expect(findDuplicate(rules, "otra cosa")).toBeUndefined();
  });

  it("ignores the rule being edited", () => {
    expect(findDuplicate(rules, "Guisper", "b")).toBeUndefined();
    expect(findDuplicate(rules, "Caption Tul", "b")?.id).toBe("a");
  });
});
