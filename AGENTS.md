# sdo-benches — Standalone Benchmark-Repo

Dieses Repo repräsentiert den **`benches/standalone`**-Branch. Es enthält Criterion-Benchmarks, eine reduzierte Gungraun/Callgrind-Suite und Phase-Profiling-Tooling (kein Library-Code).

## Struktur der Standalone-Branches

| Pfad | Branch | Zweck |
|------|--------|-------|
| `~/Documents/Repos/rust/sdo` | `main` | Haupt-Repo mit Library-Code (`sdostream`, `sdostream-clust`, `mtree`, …) |
| `~/Documents/Repos/rust/sdo-benches` | `benches/standalone` | Criterion-Benchmarks, Callgrind/Gungraun, Basis-Messungen, Phase-Profile (dieses Repo) |
| `~/Documents/Repos/rust/sdo-eval` | `eval/standalone` | Evaluations-Scripts, Baseline-Algorithmen, Ergebnis-Auswertung |

`sdo-benches` hat eine `path`-Dependency auf `../sdo/crates/*` und `../mtree` aus dem `sdo`-Haupt-Repo.

## Hinweise

- Keine Änderungen an `sdo/` Quellcode in diesem Repo.
- Keine Änderungen an `sdo-eval/`.
- Nur Messung und Dokumentation, keine Performance-Optimierung hier.
