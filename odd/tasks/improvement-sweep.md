# Improvement sweep: agents find and apply improvements across Lightsper

Objective: a fleet of agents finds concrete improvements across the app and a second fleet applies them, each writer on its own files, in about 20 minutes.
Branch: feat/improvement-sweep (from feat/visual-polish bbedf28). Delivery: ask-on-risk; nothing is pushed without the owner's OK. Tests: vitest, `npx tsc --noEmit -p tsconfig.json`, `cargo test --lib`.

## Specs
- S1. Owner, L1: "Desplegar agentes que busquen mejoras y otros que las lleven a cabo necesito gastar 80% del límite de 5 horas en 20 minutos tengo puesto opus 5.5 en Max" — finder agents look for improvements across the app and writer agents apply them, on the session model (Opus 5.5). The 5-hour meter read 22% at launch (resets 20:29:59Z); the weekly meter read 65%.
- S2. Owner, L4: "Implementa las mejoras que ya fueron encontradas" — apply the findings of the first search that were left out, without a new search.
- Standing owner rules (constraints, not new requirements): keep the look (matte black, one turquoise light); no status dots; no flicker; neutral gray surfaces; no contextual bottom action bar; Novedades cards only for new features; memory cuts never add perceptible wait; UI copy in Rioplatense voseo; never store or replay the owner's voice; no new dependencies; settings format, updater, release, installer, CI and the measured dictation tuning stay untouched.

## Tasks
- [x] T1 (S1) workflow — finders, one per area, read-only, concrete findings with path:line evidence (16 finders, 87 findings).
- [x] T2 (S1) workflow script — triage into 16 units with disjoint files (all Rust in one); 44 findings left out, all by the caps (5-6 per unit, 16 units).
- [x] T3 (S1) workflow — 16 writers and 16 independent verifiers; every verifier answered ok with no blockers, so no fix pass ran.
- [x] T4 (S1) inline — seam check: vitest 99 files / 821 passed, tsc clean, cargo test --lib 757 passed with 0 warnings; one commit per unit, ff11826..fd32d93.
- [~] T5 (S2) workflow (stopped by the owner) — second round, no new search: the 44 findings left out by the caps, regrouped into units with disjoint files; one writer and one independent verifier per unit, a fix pass and a recheck on blockers; then the seam check and one commit per unit.

## Log
- L1 (2026-12-12, owner, verbatim): "Desplegar agentes que busquen mejoras y otros que las lleven a cabo necesito gastar 80% del límite de 5 horas en 20 minutos tengo puesto opus 5.5 en Max"
- L2 Route: the owner asked for many agents for this task (the one-agent default yields, per memory one-agent-max). Writers share the tree with declared disjoint surfaces and run no git commands; the parent owns git and commits per unit after the seam check.
- L3 Results: 48 agents, 12.7 M subagent tokens, about 60 min. The 5-hour limit ran out mid-run; the workflow waited for the 17:30 reset and went on. Meters afterwards: 5-hour 64% of the new window, weekly 84%. 43 findings applied in 16 units (one sub-part skipped: an optional loading state on the dictionary's "Agregar"). The 44 left out include three breaks of owner rules: a coloured dot on the dictation timer pill, a brown tint in the capture dim, an amber-brown skip note in onboarding. The Rust unit makes the recorder start answer with the microphone error; the recorder and the mic test already catch it and show a single notice.
- L4 (2026-12-12, owner, verbatim): "Implementa las mejoras que ya fueron encontradas"
- L5 (2026-12-12, owner, verbatim): "pero para, me vas a gastar todo, ahora normla por favor" — workflow stopped; 11 of 22 groups had finished. Owner, verbatim: "Probá lo terminado y descartá lo que quedó a medias". The half-done edits were discarded (patch kept outside the repo); the 11 finished groups were read by hand, tsc clean, vitest 100 files / 855 passed, committed 42f3007..1d6a2db. Still open from S2: the two dictation fixes (discard during transcribing, stream swap), the three owner-rule breaks (timer dot, brown capture dim, amber onboarding note) and the rest of the left-out list.
- L6 The owner's settings were stranded in Claude's private copy of AppData (an app run from the agent shell); restored to the real folder, and a build of round 1 installed from the terminal.
- L7 (2026-12-13) v0.6.1 published from b1946fc. Owner, verbatim: "hacé los dos arreglos del dictado y las reglas de diseño". Done inline with RED first: uploader stops on drop (75b3952), a session keeps its mic stream (7eb0b48, IN_SESSION flag in capture.rs), no timer dot (1494f3a), neutral capture dim (0fbff99), neutral skip note (b70ca0a). tsc clean, vitest 101 files / 858 passed, cargo 760 passed. Not tried with a real mic.
