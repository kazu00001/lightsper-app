import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Digits } from "./Digits";

// A readout only stays still when every digit takes the same width; the cells
// carry the face's tabular figures (see digits.css).
describe("Digits", () => {
  it("puts every digit in its own fixed-width cell and leaves separators as text", () => {
    expect(renderToStaticMarkup(<Digits text="1:02:03.5" />)).toBe(
      '<span class="ct-dg">1</span>:<span class="ct-dg">0</span><span class="ct-dg">2</span>:' +
        '<span class="ct-dg">0</span><span class="ct-dg">3</span>.<span class="ct-dg">5</span>',
    );
  });
});
