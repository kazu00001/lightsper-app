# Feature: What's new ("Novedades") cards

- **Objective:** step-through "Novedades" cards, shown once after an update, plus a per-version list in Settings › Updates.
- **Design:** `docs/superpowers/specs/2026-12-09-novedades-design.md`.
- **Branch:** `feat/novedades` (from `feat/captiontool-v1`).
- **Delivery:** `ask-on-risk`.
- **Runners:**
  - `npm run typecheck`
  - `npm test` (vitest; `src/**` + `scripts/**/*.test.mjs`)
  - `cargo test` (run inside `src-tauri`)

## Specs

- **S1 — A Novedades button in Settings › Updates.** Verbatim: "en alguna parte podria ser dentro de actualizaciones que haya un boton de novedades y se muestren todas las nvedades de la ultima actualizacion".
  - Settings › Updates has a "Novedades" group with one row per version, newest first.
  - Each row shows "Versión x.y.z" and its date, plus a "Ver" button.
  - The last row is "Bienvenida". This follows the user's reference screenshot.
- **S2 — Show once after updating, with the app open.** Verbatim: "Sí, que aparezca una vez después de actualizar". Revised (L10): "pero que cuando vos recibas una actualizacion y hayan novedades se te abra la app en la pantalla al iniciar la computadora o que te aparezca al abrir la app entendes".
  - On the first start after an update with unseen news, Lightsper opens Settings on screen with the version's card centered over it.
  - Every kind of start counts: autostart at Windows boot (`--hidden`), the user opening the app, and the relaunch after the update installs.
  - It never repeats for that version. Closing the card leaves Settings open.
- **S3 — Step through, one feature per card.** Verbatim: "Sí, con el aviso flotante y que vayas apretando para darle al siguiente anuncio de la feature, entendes?"
  - One feature per card. "Siguiente" moves to the next card; on the last one it reads "Listo" and closes.
  - Page dots show the position.
  - "Ahora no" closes the card.
- **S4 — Close button top-left.** Verbatim: "el boton de cerrar arriba a la izquierda, mira algo asi".
  - Layout follows the reference: an art panel on top, then "Novedades de Lightsper", the dots, the title and the body, then "Ahora no" and "Siguiente".
- **S5 — Welcome card (assumption, approved with "mandale con eso").**
  - First install: when onboarding finishes, Settings opens with the "Bienvenida" card centered over it. No update card shows that time.
- **S6 — Single source of notes (assumption, approved).**
  - `src/whatsnew/changelog.json` feeds the app.
  - The release script fails preflight when the released version has no entry.
  - When no notes argument is given, the release script builds the notes for the tag, the GitHub release and `latest.json` from that entry.
- **S7 — Art drawn in code (assumption, approved).**
  - Each item may name an illustration: a small code-drawn mock in theme colours.
  - Items without one show an accent gradient with an icon.
- **S8 — Card over Settings (revised, L10).** Verbatim: "por que me aprecio antes de abrir la app? deberia abrirse la app y luego el anuncio pero me aparecio como notificacion a la derecho abajo".
  - The card the app shows by itself uses the same centered overlay inside Settings as "Ver"; the floating corner window is removed.
  - Rust keeps the card to show in a pending slot, opens Settings on Actualizaciones, and the Settings page takes the slot on mount or when told, so a page still loading never misses it.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1 S6 | inline | done (c308881) | RED observed (missing module), 7 tests green |
| T2 | S2 S5 S8 | inline | done (c308881) | 6 Rust tests green; RED not observed: tests written alongside the code |
| T3 | S3 S4 S7 S8 | inline | done (a1aec68) | RED observed, 5 card tests green; visual review in preview |
| T4 | S1 | inline | done (a1aec68) | RED observed, 3 list tests green |
| T5 | S6 | inline | done (a7edf64) | RED observed, release-lib 21 tests green |
| T7 | S2 S5 S8 | inline | done | RED observed (host test, Rust pending slot); vitest 206, cargo 324 |
| T6 | all | inline | done | typecheck ok; vitest 202 passed; cargo 323 passed; installer built; user test pending |

- **T1 — Changelog data.**
  - `changelog.json` with v0.1.1–v0.1.9 and the welcome entry.
  - `src/whatsnew/changelog.ts` with types, `releaseFor` and `entries`.
  - Tests: entries are well formed, versions are unique and sorted, and the current `package.json` version has an entry.
- **T2 — Rust show logic.**
  - Setting `lastSeenVersion`.
  - Pure `whatsnew::startup_card(...)`, unit-tested.
  - The window, the RPC `app.showWhatsNew`, `finishOnboarding` opening the welcome card, and the startup hook in place of the update toast.
- **T3 — Card UI.**
  - The `WhatsNewCard` component, its art, `whatsnew.html` and its entry, and the Vite input.
  - Tests: next/last/close, keyboard, dots.
- **T4 — Settings list.** The Novedades group in Updates.tsx with the overlay card. Test.
- **T5 — Release script.**
  - `changelogEntry` and `notesFromEntry` in release-lib, with tests.
  - The preflight check, and the notes argument made optional.
- **T6 — Checks and handover.** Full checks, a test installer, and a hand-off to the user.

## Log

- **L1 (2026-12-09)** User: "escuchame tenemos q agregar neuvas features para poder mostrar las cosas que se agregan a la app, tambien en alguna parte podria ser dentro de actualizaciones que haya un boton de novedades y se muestren todas las nvedades de la ultima actualizacion"
- **L2** User: "Sí, que aparezca una vez después de actualizar".
- **L3** User: "Sí, con el aviso flotante y que vayas apretando para darle al siguiente anuncio de la feature, entendes?"
- **L4** User: "el boton de cerrar arriba a la izquierda, mira algo asi". Two screenshots came with it, both from another app: a list of versions with "Ver" buttons, and an illustrated card with dots, "Ahora no" and "Siguiente".
- **L5** User: "mandale con eso". The design was approved.
- **L6** Show rule. The card shows only when the current version is newer than `lastSeenVersion`, or when `lastSeenVersion` is empty. A downgrade shows nothing. When no entry exists, the old "Lightsper se actualizó a la versión X." toast stays.
- **L7 (2026-12-09)** Handed off to a new session while the user asked about something else. Visual review of every art, the welcome card and 0.1.9 found one bug: the front card of the "whatsnew" art was covered by its transformed back cards. Fixed by lifting it with z-index. The temporary preview page was removed.
- **L8** T5 done. The release script reads `src/whatsnew/changelog.json`, refuses a version without cards, defaults the notes to one `- Title: body` line per card, and stamps the release date on the entry. README and docs/releasing.md are updated.
- **L9** All checks green. Commits c308881, a1aec68 and a7edf64 are on feat/novedades, not pushed. The test installer Lightsper_0.1.8_x64-setup.exe was built in ~/.cache/ctt and includes the capture fix 973a988 from the sibling session. Next: the user tests it with probar-lightsper.cmd, then decides on push, PR and the v0.1.9 release.
- **L10 (2026-12-09)** The user tested the installer. The 0.1.8 card appeared in the bottom-right corner right after install. User: "por que me aprecio antes de abrir la app? deberia abrirse la app y luego el anuncio pero me aparecio como notificacion a la derecho abajo". Then: "pero que cuando vos recibas una actualizacion y hayan novedades se te abra la app en la pantalla al iniciar la computadora o que te aparezca al abrir la app entendes, digo eso enj casod e  q no tenga la funcion de abrir automaticamente la app cuando se inciie windows, me entendes?" The parent session played it back and the user confirmed: "sí, eso mismo, hacelo". S2, S5 and S8 were rewritten; T7 is reopened for the change.
- **L11** T7 done. The floating window, whatsnew.html and its vite page are gone. Rust keeps the card in a pending slot and opens Settings on Actualizaciones; WhatsNewHost in Settings takes the slot on mount and on `whatsnew:pending`, then shows the shared WhatsNewOverlay. The welcome card after onboarding uses the same path. Downloads\probar-novedades.cmd clears uiState.lastSeenVersion; it was dry-run on a scratch copy and keeps UTF-8 without a BOM.
