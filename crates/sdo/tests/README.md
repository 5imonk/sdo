# Integrationstests (`sdo`)

## Zweck

Diese Tests prüfen die **öffentliche Batch-API** von `sdo` End-to-End: `fit`, `score_samples`, `SdoConfig` und `SdoModel`. Sie ergänzen die **Unit-Tests** in `src/` (z. B. in `train.rs`, `search.rs`), die einzelne Module isoliert testen.

Integrationstests sind kein Ersatz für `pytest` unter [`tests/`](../../tests/) (Python-Bindings), decken aber die reine Rust-Bibliothek ohne PyO3 ab.

## Inhalt (`integration.rs`)

| Test | Beschreibung |
|------|----------------|
| `fit_then_score_samples_len_and_finite` | Kleines Toy-Dataset: Fit, Scores haben Länge `n_rows` und sind endlich |
| `outlier_scores_higher` | Cluster + ein Fernpunkt: Ausreißer-Score > Median der übrigen |
| `same_seed_reproducible` | Gleicher `seed` → identische Scores |
| `score_samples_idempotent` | Zweimaliges Scoring ohne Modelländerung → gleiche Werte |
| `observers_sorted_after_fit` | Nach Fit: `observers_sorted()` monoton nach Count (desc), Index (asc) |
| `higher_rho_fewer_active` | Höheres `rho` → weniger aktive Observer |
| `fit_rejects_k_gt_n_rows` | `k > n_rows` liefert `SdoError::InvalidK` |

## How to use

```bash
# Nur Integrationstests
cargo test -p sdo --test integration

# Alle Rust-Tests inkl. Unit-Tests
cargo test -p sdo
```

Aus dem Workspace-Root:

```bash
cd /path/to/sdo
cargo test -p sdo --test integration
```

## Hinweise

- Daten sind klein (schnell); keine großen Fixtures nötig.
- Algorithmus und Parameter: siehe [README.md](../../README.md) im Repo-Root.
