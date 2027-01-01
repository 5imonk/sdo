---
name: sdo-verify
description: Runs the sdo workspace verification matrix (tests, clippy, fmt, Clust cutoffs). Use after pipeline, cutoff, RkNN, graph, scoring, sampling, or streaming changes, and before claiming a fix or feature is done.
when-to-use: cargo test, clippy, fmt, cutoffs, pipeline, RkNN, regression, CI
---

# sdo-verify

Prüft Library-Änderungen in diesem Workspace. Immer-geltende Guardrails stehen in `AGENTS.md`; dieses Skill ist nur der Ablauf.

## Wann welcher Umfang

1. **Kleine lokale Fixes** (Tippfehler, private Hilfsfunktion ohne API-Wirkung): betroffene Crate testen, z. B. `cargo test -p sdostream`.
2. **Pipeline, Cutoff, RkNN, Graph, Scoring, Sampling, Observe, Predict:** mindestens

```bash
cargo test --workspace
```

3. **RkNN- oder Cutoff-Semantik, Active-Graph, Cluster-Kanten:** zusätzlich

```bash
cargo test -p sdostream-clust --test cutoffs
```

4. **Vor einem PR auf `main` oder nach API-/Feature-Änderungen:** CI-nah, Working Directory = Repo-Root, `../mtree` muss existieren:

```bash
cargo build --workspace --locked
cargo fmt -p sdo -p sdostream -p sdostream-clust --check
cargo clippy --workspace --all-targets
cargo test --workspace --locked
cargo test --workspace --all-features --locked
```

## Nicht Teil dieses Skills

- Sibling-Repos `../sdo-eval` und `../sdo-benches` — dafür `sdo-api-break`.
- Lange Eval-, Criterion- oder Phase-Profile-Läufe, außer der Nutzer verlangt sie.

## Abschluss

Fehlgeschlagene Befehle mit Exit-Code und der ersten relevanten Fehlerzeile melden. Nicht als erledigt markieren, solange der vereinbarte Umfang rot ist.
