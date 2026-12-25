// One keyboard behaviour for every group of choices (radio groups and tab
// rows), whatever it looks like: a single Tab stop on the chosen one, and the
// arrows move the choice, like native radio buttons.

import { useLayoutEffect, useRef, type KeyboardEvent } from "react";

const CHOICES = '[role="radio"]:not(:disabled), [role="tab"]:not(:disabled)';
const choices = (group: Element | null) => Array.from(group?.querySelectorAll<HTMLElement>(CHOICES) ?? []);

/** Spread on the element that holds the choices. */
export function useRovingChoice<T extends HTMLElement = HTMLDivElement>() {
  const ref = useRef<T>(null);
  // After every render: the choices and which one is on may have changed.
  useLayoutEffect(() => {
    const all = choices(ref.current);
    const stop = all.find((el) => el.getAttribute("aria-checked") === "true" || el.getAttribute("aria-selected") === "true") ?? all[0];
    for (const el of all) el.tabIndex = el === stop ? 0 : -1;
  });
  const onKeyDown = (e: KeyboardEvent<T>) => {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const all = choices(e.currentTarget);
    const at = all.indexOf(e.target as HTMLElement);
    if (at < 0) return;
    // Up and down stay with the page on a row of tabs.
    const vertical = all[at].getAttribute("role") === "radio";
    const step = e.key === "ArrowRight" || (vertical && e.key === "ArrowDown") ? 1 : e.key === "ArrowLeft" || (vertical && e.key === "ArrowUp") ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const next = all[(at + step + all.length) % all.length];
    next.focus();
    next.click();
  };
  return { ref, onKeyDown };
}
