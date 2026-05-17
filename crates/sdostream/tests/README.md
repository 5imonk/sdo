# Integrationstests (`sdostream`)

## Zweck

End-to-End-Tests der **öffentlichen Streaming-API**: `SdoStream`, `SdoStreamConfig`, `fit_predict`, `learn`, `score`. Ergänzen Unit-Tests in `src/` und Python-`pytest` unter [`tests/`](../../tests/).

## Inhalt (`integration.rs`)

| Test | Beschreibung |
|------|----------------|
| `first_point_zero_score_and_sampled` | Erster Punkt: Score 0, Observer wird gesampelt |
| `observer_count_bounded_by_k` | Nach vielen Schritten: höchstens `k` Observer |
| `learn_batch_finite_scores` | Batch `learn`: Länge und endliche Scores |
| `score_without_update` | `score` ohne Update: deterministisch und endlich |
| `data_points_processed_increments` | Zähler verarbeiteter Punkte steigt |

## How to use

```bash
cargo test -p sdostream --test integration
cargo test -p sdostream
```

## Hinweise

- Feature-Dimension wird beim ersten `fit_predict` / `learn` aus den Daten abgeleitet (kein `n_features` im Konstruktor).
- Gemeinsame Typen (`SdoConfig`, …) aus `sdo`: siehe [README.md](../../README.md).
