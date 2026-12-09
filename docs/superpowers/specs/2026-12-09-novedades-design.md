# What's new ("Novedades") cards — design

Approved by the user on 2026-12-09 ("mandale con eso").

## Intent

People who use Lightsper should find out what each update added. Today the notes appear only before installing, as one plain paragraph, and disappear afterwards. The user wants:

- a card, shown once after an update, that steps through the new features one at a time;
- a "Novedades" list in Settings › Updates with every version (newest first) and a "Ver" button each, plus a "Bienvenida" card that presents the whole app.

Reference: the user's screenshots of another app's "Novedades" list and card (illustration on top, "Novedades de …" label, page dots, title, text, "Ahora no" + "Siguiente").

## Goals

- One card per feature; "Siguiente" moves on, and on the last card it reads "Listo".
- The close button sits at the **top-left** (user's explicit request).
- After an update: the card appears once, by itself, centered over Settings, which opens on its own at the next start.
- First install: after onboarding, the "Bienvenida" card appears instead.
- Settings › Updates › Novedades: one row per version, with its date and "Ver"; the last row is "Bienvenida". "Ver" opens the same card.
- One source for the notes: the changelog file that ships in the app also feeds the GitHub release text and `latest.json`.

## Non-goals and anti-goals

- No network fetch for notes: they ship inside the app and work offline.
- No screenshots: the art is drawn in code, so it is sharp and follows the theme colours.
- Never show the same version's card twice on its own, and never show it while onboarding is open.

## Approaches considered

1. **A clickable floating card window (chosen).** It is consistent with Lightsper's floating toasts and does not interrupt. The user picked it.
2. Open Settings straight on Novedades: too invasive, because Lightsper starts with Windows.
3. Add steps to the existing toast: the toast is 420×72 and click-through. It is too small for an illustrated card, and its no-activate setup would fight the buttons.

## Design

**Data.** `src/whatsnew/changelog.json` holds:

- `releases`: newest first, each `{ version, date (YYYY-MM-DD), items: [{ title, body, art? }] }`.
- `welcome`: `{ items: [...] }`.

The frontend imports it. Rust reads it with `include_str!` to know whether a version has an entry.

**When the card shows.** This is a pure Rust function, unit-tested. Its inputs are `onboarding_done`, `last_seen_version` (a new persisted setting, default `""`), the current version, and whether the changelog has an entry for it.

- `onboarding_done` is false: nothing at startup. `finishOnboarding` opens the welcome card and sets `last_seen_version` to the current version.
- `last_seen_version` is not the current version and an entry exists: show that version's card, then set `last_seen_version`. This replaces the "Lightsper se actualizó…" toast.
- No entry for the current version: keep today's toast and set `last_seen_version`.
- Already seen: nothing.

**Shown over Settings (revised 2026-12-09 after the user's test).**

- The first version used a floating card in the bottom-right corner. The user rejected it: the card showed up before the app did, like a notification. The card now opens with the app.
- When a card is due, at any start (Windows autostart included) or when onboarding finishes, Rust stores the target in a pending slot and opens Settings on Actualizaciones.
- The Settings page takes the slot on mount, and again when Rust emits `whatsnew:pending` (for a window that is already open). It shows the card centered over Settings, using the same overlay as "Ver". Closing the card leaves Settings open.

**Settings list.**

- It is a new group "Novedades" in Updates.tsx, using the existing `Group`, `Field` and `Button` components.
- "Ver" opens the same card component as an in-page overlay over Settings, not a separate window.

**Card component.** `WhatsNewCard` is shared by the floating window and Settings. It has:

- the close button top-left;
- an art panel: a soft gradient from the theme accent plus a small code-drawn mock of the feature, or an icon when there is no art;
- the label "Novedades de Lightsper · v0.1.9", or "Bienvenida a Lightsper";
- page dots you can click, the title, and the body;
- the buttons "Ahora no" (secondary) and "Siguiente"/"Listo" (primary).

Keys: → and Enter go to the next card, ← to the previous one, Esc closes. The slide between cards is subtle and honours reduced motion. Only theme tokens are used, so all six themes work.

**Release flow.** `release.mjs` preflight fails when `changelog.json` has no entry with at least one item for the version being released. The notes argument becomes optional: when it is left out, the tag message, the GitHub release body and `latest.json` notes are built from the entry.

**Content.**

- Entries for v0.1.1–v0.1.8 are rewritten from their GitHub release notes into short items.
- v0.1.9 is the release that ships this feature, and its entry presents the feature.
- The welcome card holds about five items: dictation, capture, recording, clipboard and shelf, and settings.

## Calls made by Claude (user may correct)

- Bienvenida after onboarding on first install (taken from the reference).
- The Settings "Ver" opens an overlay inside Settings, not the floating window.
- ~~The floating card sits bottom-right.~~ Replaced: the card opens over Settings (user's request after testing).
- `last_seen_version` replaces the `updated-to` marker for deciding; the marker stays for the toast fallback.
