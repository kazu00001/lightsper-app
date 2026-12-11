// Fixed-width digits for the recording readouts (bar clock, recorder timer,
// trimmer times). Each digit gets a cell that uses the face's tabular
// figures (digits.css), so a ticking readout keeps its width. Kept with the
// recording windows (recbar, recorder, trimmer), like ./icons.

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
