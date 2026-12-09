// What's new: the notes of every release, shipped inside the app.
// changelog.json is the single source: the release script builds the GitHub
// and updater notes from it, and Rust reads it to know which versions have a
// card (see whatsnew.rs).

import data from "./changelog.json";

export const ART_IDS = [
  "dictation",
  "mic",
  "speed",
  "draw",
  "record",
  "capture",
  "clipboard",
  "shelf",
  "update",
  "whatsnew",
  "startup",
  "settings",
  "logo",
] as const;
export type ArtId = (typeof ART_IDS)[number];

export interface WhatsNewItem {
  title: string;
  body: string;
  art?: ArtId;
}

export interface Release {
  version: string;
  /** YYYY-MM-DD */
  date: string;
  items: WhatsNewItem[];
}

export type Card = { kind: "release"; version: string; items: WhatsNewItem[] } | { kind: "welcome"; items: WhatsNewItem[] };

/** Newest first. */
export const RELEASES = data.releases as Release[];
export const WELCOME = data.welcome as WhatsNewItem[];

/** Numeric x.y.z comparison: positive when `a` is newer. */
export function compareVersions(a: string, b: string): number {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);
  for (let i = 0; i < 3; i++) {
    const d = (pa[i] || 0) - (pb[i] || 0);
    if (d !== 0) return d;
  }
  return 0;
}

/** The card for a version, or the welcome card for "welcome". */
export function cardFor(target: string): Card | null {
  if (target === "welcome") return { kind: "welcome", items: WELCOME };
  const r = RELEASES.find((x) => x.version === target);
  return r ? { kind: "release", version: r.version, items: r.items } : null;
}
