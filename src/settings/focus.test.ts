// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { focusByData } from "./focus";

afterEach(() => {
  document.body.innerHTML = "";
});

describe("focusByData", () => {
  it("focuses the row whose data value matches, even with characters a selector would need escaped", () => {
    document.body.innerHTML = `<div id="list"><button data-id="a">A</button><button data-id='b"1'>B</button></div>`;
    const list = document.getElementById("list")!;
    expect(focusByData(list, "id", 'b"1')).toBe(true);
    expect(document.activeElement?.textContent).toBe("B");
  });

  it("leaves focus alone when no row matches or the list is gone", () => {
    document.body.innerHTML = `<div id="list"><button data-edit="a">A</button></div>`;
    const before = document.activeElement;
    expect(focusByData(document.getElementById("list"), "edit", "zz")).toBe(false);
    expect(focusByData(null, "edit", "a")).toBe(false);
    expect(document.activeElement).toBe(before);
  });
});
