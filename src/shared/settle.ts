// Bounded waits before a window reports ready: the page may hold its hidden
// window a moment for fonts or a background image, never indefinitely.

/** Resolve when `p` settles (either way) or after `ms`, whichever is first. */
export function settleWithin(p: Promise<unknown>, ms: number): Promise<void> {
  return new Promise<void>((resolve) => {
    const t = setTimeout(resolve, ms);
    const done = () => {
      clearTimeout(t);
      resolve();
    };
    p.then(done, done);
  });
}

/** The page's web fonts finished loading (or one face, when named), capped at `ms`. */
export function fontsLoaded(ms: number, face?: string): Promise<void> {
  const fonts = (document as { fonts?: FontFaceSet }).fonts;
  if (!fonts) return Promise.resolve();
  return settleWithin(face ? fonts.load(face) : fonts.ready, ms);
}
