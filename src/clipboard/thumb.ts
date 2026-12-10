// Thumbnails (clipboard rows and shelf items) fade in once decoded instead
// of popping in a frame or two after their row appears. An image that is
// already decoded (memory cache) shows at once; only a pending one starts
// transparent. The CSS pairs `img[data-loading] { opacity: 0 }` with an
// opacity transition on the image.

import type { SyntheticEvent } from "react";

/** Ref callback: mark an image that is still loading. Module-level, so React
 *  calls it once per mounted image. */
export function markLoading(img: HTMLImageElement | null): void {
  if (img && !img.complete) img.dataset.loading = "";
}

/** onLoad handler: the image is decoded, let it fade in. */
export function markLoaded(e: SyntheticEvent<HTMLImageElement>): void {
  delete e.currentTarget.dataset.loading;
}
