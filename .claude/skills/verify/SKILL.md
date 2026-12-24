---
name: verify
description: "Trigger: verify, check, test or screenshot a UI change; before calling any src/ change done. Opens Lightsper's windows in a browser with a fake backend."
license: MIT
metadata:
  author: "kazu00001"
  version: "1.0"
---

# Verify Lightsper in a browser

The goal: see the change working with your own eyes before you say it is done.
Every window runs in a plain browser with a typed fake of the Rust side
(`src/verify/`), so nothing is installed and the owner's app is never touched.

## Hard rules

- Never launch the desktop app or its installer from the agent shell: it runs
  against a private copy of AppData and strands the owner's settings.
- Never edit a window to make the preview pass. Fix the fake or the scene.
- A green gallery proves the pages load. It does not prove the change looks or
  behaves right: open the scene, use it, and look at a screenshot.

## Start

1. Start the server with the browser pane's `preview_start`, name `verify`
   (port 1421). If the name is unknown, add it to `.claude/launch.json`:
   `{ "name": "verify", "runtimeExecutable": "npm", "runtimeArgs": ["run", "verify"], "port": 1421 }`
2. Open `/src/verify/gallery.html` and run `await window.verifyResult`. It
   lists each scene that never got ready, showed nothing, logged an error or
   called an RPC the fake does not know.

## Look closer

| Need | How |
| --- | --- |
| Some scenes | `gallery.html?only=tray,settings-app` (scene id or page) |
| Light mode, low power | add `&mode=light` or `&power=light` |
| One window, to click and type | follow its link: `/capture.html?scene=capture-image` |
| What the page asked Rust | `window.__verify.calls` |
| Something Rust would send | `window.__verify.emit("toast:show", {...})` |
| A state with no scene yet | add it to `src/verify/scenes.ts` |

Check what the change could break: dark and light, long and empty text, keyboard
focus, and the rules in `docs/DESIGN.md`.

## What this cannot prove

Rust and Windows behaviour: hotkeys, audio, paste, encoding, window placement,
transparency, the updater. Cover those with `cargo test --lib`, and list what is
left for the owner to try in the real app.

## Report

Say which scenes you opened, what you did in them and what you saw, with a
screenshot. Then the output of `npm run typecheck` and `npm test`, and what you
could not check.
