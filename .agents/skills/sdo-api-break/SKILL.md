---
name: sdo-api-break
description: Rebuilds sibling sdo-eval and sdo-benches after public sdo API, config, or outcome changes. Use when crate public APIs, config defaults that callers read, or sdostream-clust labels/scores change, or before a PR to main that touches those surfaces.
when-to-use: public API, sdostream-clust, sdo-eval, sdo-benches, sibling, breaking change
---

# sdo-api-break

`cargo test --workspace` in diesem Repo deckt die Sibling-Checkouts **nicht** ab. Beide nutzen Path-Dependencies auf `../sdo/crates/*`.

## Wann

Öffentliche APIs, Config-Felder, Outcome-Typen, Re-Exports oder Defaults, die Eval oder Benches lesen. Besonders `sdostream-clust`.

## Ablauf

1. Prüfen, ob die Checkouts existieren: `../sdo-eval`, `../sdo-benches`. Fehlt eines, das melden und nicht klonen.
2. Workspace-Tests hier zuerst (`sdo-verify`), falls noch nicht gelaufen.
3. In den Siblings mindestens bauen:

```bash
cargo build --manifest-path ../sdo-eval/Cargo.toml
cargo build --manifest-path ../sdo-benches/Cargo.toml
```

4. Wenn die API-Änderung Aufrufe oder Defaults betrifft, zusätzlich `cargo test` in dem Sibling, das die geänderte Fläche nutzt.
5. Path-Dependencies nicht stillschweigend auf Git umstellen.

## Nicht Teil dieses Skills

- Volle ARFF-Eval, Dashboard-Läufe, Criterion oder Phase-Profile, außer der Nutzer verlangt sie.
- Die Python-Experimente `../sdo-cluster-metrics` und `../sdo-ipw-sampling` — die hängen nicht an den Rust-Crate-APIs.
- Änderungen am `sdo`-Quellcode aus den Sibling-Bäumen heraus.
