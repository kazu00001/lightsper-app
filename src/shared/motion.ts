// How much motion a page may use.
//
// Liviano (appearance.power, set on the root by theme.ts) keeps the
// look but drop what costs while nothing happens: frame loops, live meters,
// looping animations, blur. The system "reduce motion" setting asks for still
// pages too, without the rest of low power.

/** Liviano is on for this page. */
export function isLowPower(): boolean {
  return document.documentElement.dataset.lite === "on";
}

/** Draw still: low power, or Windows asks for less motion. */
export function lessMotion(): boolean {
  if (isLowPower()) return true;
  return typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}
