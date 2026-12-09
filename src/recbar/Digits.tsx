// Fixed-width digits for the recording readouts (bar clock, recorder timer,
// trimmer times). The display face has proportional digits and no `tnum`
// feature, so `font-variant-numeric: tabular-nums` does nothing; each digit
// gets a cell as wide as the widest one instead. Kept with the recording
// windows (recbar, recorder, trimmer), like ./icons.

import "./digits.css";

const DIGIT = /[0-9]/;

/** `text` with each 0-9 in a fixed-width cell; ':' and '.' stay plain text. */
export function Digits({ text }: { text: string }) {
  return (
    <>
      {Array.from(text, (ch, i) =>
        DIGIT.test(ch) ? (
          <span key={i} className="ct-dg">
            {ch}
          </span>
        ) : (
          ch
        ),
      )}
    </>
  );
}
