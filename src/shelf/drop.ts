// What a drop on the shelf keeps. The shelf takes any drag: files (from
// Explorer, the clipboard panel or a browser), links and plain text.

/** The part of `DataTransfer` the plan reads. */
export interface DropData {
  files: { length: number };
  getData(type: string): string;
}

export type DropPlan = { kind: "files" } | { kind: "text"; text: string };

/** Message the page posts, with the dropped `File`s, so the app can read
 *  their paths (WebView2 `postMessageWithAdditionalObjects`). */
export const DROP_MESSAGE = "lightsper:shelf-drop";

export function dropPlan(dt: DropData): DropPlan | null {
  if (dt.files.length > 0) return { kind: "files" };
  const link = dt
    .getData("text/uri-list")
    .split(/\r?\n/)
    .map((l) => l.trim())
    .find((l) => l && !l.startsWith("#"));
  if (link) return { kind: "text", text: link };
  const text = dt.getData("text/plain");
  return text.trim() ? { kind: "text", text } : null;
}

interface WebView2 {
  postMessageWithAdditionalObjects?: (message: string, objects: unknown) => void;
}

/** Hand dropped files to the app. False when this webview cannot. */
export function postFiles(files: unknown): boolean {
  const wv = (window as unknown as { chrome?: { webview?: WebView2 } }).chrome?.webview;
  if (!wv?.postMessageWithAdditionalObjects) return false;
  wv.postMessageWithAdditionalObjects(DROP_MESSAGE, files);
  return true;
}
