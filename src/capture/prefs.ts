// Per-machine conveniences of the overlay that have no field in settings.uiState.
const COLLAPSED = "capture.toolsCollapsed";

export function loadCollapsed(): boolean {
  try {
    return localStorage.getItem(COLLAPSED) === "1";
  } catch {
    return false;
  }
}

export function saveCollapsed(v: boolean): void {
  try {
    localStorage.setItem(COLLAPSED, v ? "1" : "0");
  } catch {
    // Storage unavailable: the bar simply opens expanded next time.
  }
}
