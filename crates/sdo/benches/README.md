# Benchmarks (`sdo`)

## Zweck

Criterion-Benchmarks für **Batch-SDO**: Trainingszeit (`fit`) und Scoring-Zeit (`score_samples`) auf synthetischen Daten. Dienen der **Performance-Übersicht** und Regressionen bei Optimierungen — kein festes CI-Zeitlimit.

## Inhalt (`sdo_bench.rs`)

Zwei Benchmark-Gruppen, jeweils mit **10 000** Zeilen und `(k, dim)` ∈ {(50, 8), (50, 32), (200, 32)}:

| Gruppe | Was gemessen wird |
|--------|-------------------|
| `fit` | Pro Iteration: volles Training (`fit`) auf frischen Zufallsdaten |
| `score` | Modell einmal trainiert; pro Iteration nur `score_samples` auf allen Zeilen |

Feste Hyperparameter pro Lauf: `x = 5`, `rho = 0.3`, `seed = 42` (Daten: `ChaCha8Rng` Seed 0).

## How to use

```bash
# Alle Benchmarks (Release empfohlen)
cargo bench -p sdo

# Nur eine Gruppe
cargo bench -p sdo -- fit
cargo bench -p sdo -- score

# Optional: Baseline speichern / vergleichen
cargo bench -p sdo -- --save-baseline main
cargo bench -p sdo -- --baseline main
```

HTML-Reports (Feature `html_reports` in `Cargo.toml`):

```text
target/criterion/report/index.html
```

## Hinweise

- Erster Lauf kompiliert Benchmarks im Release-Modus — kann einige Minuten dauern.
- Laufzeit skaliert mit `n`, `k`, `dim` und CPU-Kernen (`rayon` im Training).
- Streaming-Benchmarks: [`crates/sdostream/benches/README.md`](../sdostream/benches/README.md).
