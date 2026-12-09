# Audit fixes (docs/audit-2026-12-09.md)

Objective: implement every finding of the 2026-12-09 audit. Branch: fix/audit-2026-12 (sector branches merged in).
Delivery: single-pr (local commits only; push/release are the user's call). Test runners: `cargo test` (src-tauri), `npm test` (vitest), `npm run typecheck`.

## Specs

- S1: User request, verbatim: "ahce todo y no pares hasta termianr" — implement all findings of docs/audit-2026-12-09.md (sections 2.1–2.9), batches 1–7 and "Later / measure first".
- S2: Each fix keeps existing behavior that the finding does not mention; each behavior fix gets a test when a deterministic runnable test is possible (RED before GREEN).
- S3: Findings marked unconfirmed: confirm from code first; if the fix is safe without runtime confirmation, implement it; otherwise leave a documented reason in the Log.
- S4: Large-effort items (D9 resident whisper, R9 GPU-only pipeline, U3 CI release, U5 key protection) may be implemented partially when a full change cannot be verified without running the app or user secrets; the remainder is recorded with the exact next step.
- S5: All UI copy stays in Spanish (existing product language); code, comments, commits in English. Conventional commits, no AI attribution.

## Tasks

| ID | Specs | Findings | Route | Status | Commits |
|---|---|---|---|---|---|
| T1 | S1-S5 | Dictation D1–D13 | delegated (parallel unit, worktree) | done (D4, D9 partial; D8 skipped: device name cannot tell Bluetooth apart) | 3c934bd 0016f7f 42625e5 93694c1 |
| T2 | S1-S5 | Capture C1–C11, media history (N4, N6) | delegated (parallel unit, worktree) | done (C1, C2 partial: no HWND cache, folder not moved; C5 unmeasured) | 41ff762 383571d 37efade |
| T3 | S1-S5 | Recording R1–R14, S2, U11, Y6 handler side | delegated (parallel unit, worktree) | done (R9 partial: -debug_ts kept) | 1aab6bc 43a2d84; on_exit wiring 1abcd03 |
| T4 | S1-S5 | Clipboard K1–K15 | delegated (parallel unit, worktree) | done | 0562435 6119019 f41cd5d |
| T5 | S1-S5 | Settings/onboarding/shared S1, S3–S11, N3 | delegated (parallel unit, worktree) | done | 2c0f377 0f427f6 1bb40e5 196cbdc b0e53d8 |
| T6 | S1-S5 | System Y1–Y9, X1, X2 (config side), sleep/resume | delegated (parallel unit, worktree) | done (Y1 native recframe window not done) | 73293ae 4c26b0f 3e14b05 abb8d25 8b7e4e5 af8ae47 |
| T7 | S1-S5 | Data N1, N2, N5, N7, S4 (rpc logging), K15/X2 (rpc side) | delegated (parallel unit, worktree) | done (N7: no change needed, Tauri hands a borrowed body and the bitmap build runs on another thread) | 5b9b554 257076d 4b9ca87 3029814 |
| T8 | S1-S5 | Updates/release U1–U10 | delegated (parallel unit, worktree) | done (U3 workflow never run; U5 key password needs a key rotation by the user) | 31c43ce 3194934 bde3238; U1 wiring fa0abe2 |
| T9 | S1-S2 | Merge, full suites, verifier on high-risk items | inline + verifier | done | fa0abe2 1abcd03 ecb13f5 f6bbbc8 a80939d 6585e73 |

Route evidence: 8 independent units with disjoint edit surfaces, each several files and 100+ lines → Writer trigger (a) parallelism. Worktrees because Rust compiles the whole crate: an in-progress edit in one unit would break every other unit's build in a shared tree.
Risk: items 1 (DB recovery, settings file handling), 2 (permissions/CSP), 4 (concurrency: hotkeys, kbhook, settings lock), 5 (release/CI) → independent verifier at the end.

## Log

- L1 (2026-12-09, user): "ahce todo y no pares hasta termianr"
- L2: Audit report committed as baseline; sector writers launched in isolated worktrees sharing CARGO target dir (src-tauri/.cargo/config.toml).
- L3: All 8 units merged into fix/audit-2026-12 without conflicts. Parent wiring: busy::ensure_not_installing at dictation/recording start (fa0abe2), recording::on_exit on RunEvent::Exit (1abcd03).
- L4: Merged-branch checks: `npm run typecheck` clean; `npm test` 28 files / 172 passed; `cargo test` 314 passed, 0 failed, 1 ignored. Independent verifier launched over persisted data, CSP/capabilities, concurrency, release/CI and window lifecycle.
- L5: Not exercised in the running app (agent shell must not launch Lightsper): audio devices, WebView2, CSP in production, hooks, ffmpeg paths, release workflow.
- L6: Verifier (independent, read-only): windows lifecycle and concurrency pass; defects found and fixed with regression tests seen failing first (vitest) or added with the fix (Rust):
  - Shelf window lost drag permission → `shelf` added to window-chrome capability (ecb13f5, scripts/capabilities.test.mjs).
  - CI multi-command steps ran in pwsh, masking failures → job-level `shell: bash`; release fetches the annotated tag before reading notes (f6bbbc8, scripts/workflows.test.mjs).
  - Orphan sweep could delete every capture after a DB recovery/in-memory fallback → sweep only on the real, fully read, non-empty history (a80939d, `no_orphan_sweep_unless_the_real_history_was_fully_read`).
  - `busy_timeout` set after WAL switch → moved first (`a_briefly_locked_database_is_still_opened`); legacy path compare now case-insensitive (`removal_ignores_path_case`); invalid settings file that cannot be backed up is kept via the unreadable path.
  - Not fixed, documented: narrow race between a start passing `ensure_not_installing` and `begin_install` (window of a few instructions; flags always reset on error).
- L7: Final checks: typecheck clean; vitest 30 files / 176 passed; cargo test 317 passed, 0 failed, 1 ignored. Worktrees and unit branches removed after merge.
- L8: Pending for the user: try the build on the real machine (audio devices, CSP in a production build, hooks, ffmpeg), push/PR, GitHub secrets for release.yml, signing-key rotation (docs/releasing.md), confirm legacy CaptionTool removal in a VM.
