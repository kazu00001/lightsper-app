# Improvement sweep: agents find and apply improvements across Lightsper

Objective: a fleet of agents finds concrete improvements across the app and a second fleet applies them, each writer on its own files, in about 20 minutes.
Branch: feat/improvement-sweep (from feat/visual-polish bbedf28). Delivery: ask-on-risk; nothing is pushed without the owner's OK. Tests: vitest, `npx tsc --noEmit -p tsconfig.json`, `cargo test --lib`.

## Specs
- S1. Owner, L1: "Desplegar agentes que busquen mejoras y otros que las lleven a cabo necesito gastar 80% del límite de 5 horas en 20 minutos tengo puesto opus 5.5 en Max" — finder agents look for improvements across the app and writer agents apply them, on the session model (Opus 5.5). The 5-hour meter read 22% at launch (resets 20:29:59Z); the weekly meter read 65%.
- Standing owner rules (constraints, not new requirements): keep the look (matte black, one turquoise light); no status dots; no flicker; neutral gray surfaces; no contextual bottom action bar; Novedades cards only for new features; memory cuts never add perceptible wait; UI copy in Rioplatense voseo; never store or replay the owner's voice; no new dependencies; settings format, updater, release, installer, CI and the measured dictation tuning stay untouched.

## Tasks
- [ ] T1 (S1) workflow — finders, one per area, read-only, concrete findings with path:line evidence.
- [ ] T2 (S1) workflow script — triage: drop out-of-bounds findings, group the rest into units with disjoint files (all Rust in one unit).
- [ ] T3 (S1) workflow — one writer per unit in the shared tree with declared surfaces (test first where a test can fail), one verifier per unit, one fix pass and a recheck on blockers.
- [ ] T4 (S1) inline — seam check (vitest, tsc, cargo test --lib), one commit per unit, report.

## Log
- L1 (2026-12-12, owner, verbatim): "Desplegar agentes que busquen mejoras y otros que las lleven a cabo necesito gastar 80% del límite de 5 horas en 20 minutos tengo puesto opus 5.5 en Max"
- L2 Route: the owner asked for many agents for this task (the one-agent default yields, per memory one-agent-max). Writers share the tree with declared disjoint surfaces and run no git commands; the parent owns git and commits per unit after the seam check.
