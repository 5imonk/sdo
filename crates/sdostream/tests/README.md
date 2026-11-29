# Integrationstests (`sdostream`)

## Zweck

End-to-End-Tests der **öffentlichen Streaming-API**: `SdoStream`, `SdoStreamConfig`, `fit_predict`, `learn`, `score`, `score_point`. Ergänzen Unit-Tests in `src/`.

## Inhalt (`integration.rs`)

| Test | Beschreibung |
|------|----------------|
| `starts_with_k_observers` | Modell startet mit genau `k` Observern |
| `first_point_finite_score` | Erster Punkt: endlicher Score |
| `observer_count_stays_k` | Nach vielen Schritten: weiterhin `k` Observer |
| `learn_batch_finite_scores` | Batch `learn`: Länge und endliche Scores |
| `score_without_update` | `score` ohne Update: deterministisch und endlich |
| `score_point_without_update` | `score_point` idempotent und gleich zu Batch-`score` |
| `data_points_processed_increments` | Zähler verarbeiteter Punkte steigt |

## Inhalt (`reproducibility.rs`)

| Test | Beschreibung |
|------|----------------|
| `same_seed_incremental_reproducible` | Gleicher Seed, Incremental: zwei Läufe (~2500 Punkte) → bitgleiche Scores/`sampled` |
| `same_seed_parallel_reproducible` | Gleicher Seed, Parallel-Chunks: Self-Repro (nicht vs. Incremental) |
| `same_seed_concept_drift_arff_reproducible` | `#[ignore]`: ~10k ARFF aus Sibling-`data/` bzw. `SDO_DATA_DIR` |

## How to use

```bash
cargo test -p sdostream --test integration
cargo test -p sdostream --test reproducibility
cargo test -p sdostream --test reproducibility --release -- --ignored
cargo test -p sdostream
```

## Hinweise

- Feature-Dimension wird beim ersten `fit_predict` / `learn` aus den Daten abgeleitet (kein `n_features` im Konstruktor).
- Gemeinsame Typen (`SdoConfig`, …) aus `sdo`: siehe [README.md](../../README.md).
- ARFF-Repro erwartet `../data/example/concept_drift.arff` relativ zum Workspace (wie sdo-eval) oder `SDO_DATA_DIR`.
