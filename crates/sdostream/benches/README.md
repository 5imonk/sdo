# Benchmarks (`sdostream`)

## Zweck

Criterion-Benchmark für **SDOstream**: ein kompletter Durchlauf über **10 000** Punkte mit `fit_predict` pro Zeile (Modell wird neu aufgebaut). Performance-Smoke, kein CI-Gate.

## Inhalt (`sdostream_bench.rs`)

| Gruppe | Beschreibung |
|--------|----------------|
| `fit_predict` | Pro Iteration: neuer `SdoStream`, alle `n` Zeilen sequentiell mit `fit_predict` |

Parameter-Raster: `(k, dim)` ∈ {(50, 8), (50, 32), (200, 32)}, `x = 5`, `t = 10_000`, `rho = 0.1`, `seed = 42`. `n_features` wird im Config für den Bench vorab gesetzt.

## How to use

```bash
cargo bench -p sdostream

# Nur die fit_predict-Gruppe
cargo bench -p sdostream -- fit_predict

# HTML-Report
# → target/criterion/report/index.html
```

## Hinweise

- Deutlich langsamer als Batch-`sdo`, da jeder Schritt das Modell aktualisiert.
- Batch-Benchmarks: [`crates/sdo/benches/README.md`](../sdo/benches/README.md).
