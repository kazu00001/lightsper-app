// Pure helpers for the recorder window.

/** Extensions offered by "Elegir archivo" (audio first, then video). */
export const MEDIA_EXTS = ["wav", "mp3", "ogg", "oga", "opus", "flac", "webm", "m4a", "aac", "mp4", "mov", "mkv", "aiff", "aif", "caf", "wma"];

export function extOf(path: string): string {
  const name = fileName(path);
  const i = name.lastIndexOf(".");
  return i > 0 ? name.slice(i + 1).toLowerCase() : "";
}

export function isMediaPath(path: string): boolean {
  return MEDIA_EXTS.includes(extOf(path));
}

export function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] ?? path;
}

/** Saving is enabled only when the edited text differs and is not empty. */
export function canSave(original: string, edited: string): boolean {
  return edited.trim().length > 0 && edited.trim() !== original.trim();
}

/** A deleted pending row fades out for this long (--dur-exit) before it goes. */
export const LEAVE_MS = 130;
