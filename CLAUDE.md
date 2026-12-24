# Commands
- Install: npm ci
- Typecheck: npm run typecheck
- Tests: npx vitest run (one file: npx vitest run path/to/file.test.tsx)
- Rust tests: cd src-tauri && cargo test --lib (run from src-tauri so its .cargo/config.toml target-dir applies; from the repo root the build lands in src-tauri/target and the linker fails on the long path)
- See a UI change working before you call it done: the `verify` skill (npm run verify) opens every window in a browser with a fake backend.
- CI builds the Windows installer on every push. Check a branch with `gh run list --branch <branch>` and read failures with `gh run view <id> --log-failed`.

# Gotchas
- src-tauri/.cargo/config.toml points target-dir at a personal path on purpose; CI overrides it with CARGO_TARGET_DIR. Leave it.
- .atl/ is written by another tool. Never stage it.
- Releases follow docs/releasing.md. A version with new features needs its cards in src/whatsnew/changelog.json; fixes never get a card.
- The signing key lives outside the repo, in ~/.tauri/, and has no password, so anyone who reads it can sign updates for every user.

# Read before you decide
- docs/PRODUCT.md: what the app is for, which trade-offs are decided, where user data may go.
- docs/DESIGN.md: the look, what the owner has ruled out, the states every screen handles.
- docs/contracts.md: module boundaries, events and latency rules.

# Owner's product rules
- Keep the look: matte black, one turquoise light, neutral gray surfaces. No status dots, no flicker, no contextual bottom action bar. scripts/design-rules.test.mjs checks part of this.
- UI copy in Rioplatense Spanish with voseo; code, comments and commits in English.
- Never store or replay the owner's voice.

# How the owner works
- Task logs live in odd/tasks/<feature>.md; specs and plans go in docs/superpowers/.
