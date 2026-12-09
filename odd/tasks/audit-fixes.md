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
| T1 | S1-S5 | Dictation D1–D13 | delegated (parallel unit, worktree) | pending | |
| T2 | S1-S5 | Capture C1–C11, media history (N4, N6) | delegated (parallel unit, worktree) | pending | |
| T3 | S1-S5 | Recording R1–R14, S2, U11, Y6 handler side | delegated (parallel unit, worktree) | pending | |
| T4 | S1-S5 | Clipboard K1–K15 | delegated (parallel unit, worktree) | pending | |
| T5 | S1-S5 | Settings/onboarding/shared S1, S3–S11, N3 | delegated (parallel unit, worktree) | pending | |
| T6 | S1-S5 | System Y1–Y9, X1, X2 (config side), sleep/resume | delegated (parallel unit, worktree) | pending | |
| T7 | S1-S5 | Data N1, N2, N5, N7, S4 (rpc logging), K15/X2 (rpc side) | delegated (parallel unit, worktree) | pending | |
| T8 | S1-S5 | Updates/release U1–U10 | delegated (parallel unit, worktree) | pending | |
| T9 | S1-S2 | Merge, full suites, verifier on high-risk items | inline + verifier | pending | |

Route evidence: 8 independent units with disjoint edit surfaces, each several files and 100+ lines → Writer trigger (a) parallelism. Worktrees because Rust compiles the whole crate: an in-progress edit in one unit would break every other unit's build in a shared tree.
Risk: items 1 (DB recovery, settings file handling), 2 (permissions/CSP), 4 (concurrency: hotkeys, kbhook, settings lock), 5 (release/CI) → independent verifier at the end.

## Log

- L1 (2026-12-09, user): "ahce todo y no pares hasta termianr"
- L2: Audit report committed as baseline; sector writers launched in isolated worktrees sharing CARGO target dir (src-tauri/.cargo/config.toml).
