// A row of choices where one glass pill slides under the chosen one
// (radiogroup: arrows move the choice, like native radio buttons).

import { useLayoutEffect, useRef } from "react";
import { useRovingChoice } from "../shared/ui/roving";

export interface SegmentedOption {
  value: string;
  label: string;
}

export function Segmented({ label, value, options, onChange }: { label: string; value: string; options: SegmentedOption[]; onChange: (v: string) => void }) {
  const roving = useRovingChoice();
  const ref = roving.ref;
  const pill = useRef<HTMLSpanElement>(null);
  const placed = useRef(false);

  // The pill follows the chosen option; the first placement does not slide.
  useLayoutEffect(() => {
    const on = ref.current?.querySelector<HTMLElement>('[aria-checked="true"]');
    const p = pill.current;
    if (!on || !p) return;
    if (!placed.current) p.style.transition = "none";
    p.style.width = `${on.offsetWidth}px`;
    p.style.transform = `translateX(${on.offsetLeft}px)`;
    p.style.opacity = "1";
    if (!placed.current) {
      void p.offsetWidth;
      p.style.transition = "";
      placed.current = true;
    }
  });

  return (
    <div {...roving} className="seg" role="radiogroup" aria-label={label}>
      <span ref={pill} className="seg__pill" aria-hidden />
      {options.map((o) => {
        const on = o.value === value;
        return (
          <button key={o.value} type="button" role="radio" aria-checked={on} onClick={() => !on && onChange(o.value)}>
            {o.label}
          </button>
        );
      })}
    </div>
  );
}
