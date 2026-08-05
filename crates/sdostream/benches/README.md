# Benchmarks (`sdostream`)

## Zweck

Criterion- und Python-Benchmarks für **SDOstream**. Performance-Smoke, kein CI-Gate / kein Regression-Gate.

## Rust (`sdostream_bench.rs`)

| Gruppe | Beschreibung |
|--------|----------------|
| `learn_chunk_size` | Parallel-`learn` mit Sweep über `chunk_size` |
| `fit_predict_row` | Alle `n` Zeilen sequentiell mit `fit_predict` |
| `learn_incremental` / `learn_parallel` | Batch-`learn` |

Parameter-Raster: `(k, dim)` ∈ {(50, 32), (200, 32)}, `n = 10_000`, `x = 5`, `t = 10_000`, `rho = 0.1`, `seed = 42`.

```bash
cargo bench -p sdostream

# Nur eine Gruppe
cargo bench -p sdostream -- fit_predict

# HTML-Report
# → target/criterion/report/index.html
```

## Python (`benches/test_sdostream_bench.py`)

pytest-benchmark, gespiegelt zu den Rust-Szenarien (`learn` incremental/parallel, `row_wise`, Python-1-Zeilen-Loop). Liegt **nicht** unter dem Default-`testpaths` (`tests/`).

```bash
maturin develop --release
pip install -e ".[dev]"
pytest benches/ --benchmark-only
```

## Hinweise

- Deutlich langsamer als Batch-`sdo`, da jeder Schritt das Modell aktualisiert.
- Batch-Benchmarks: [`crates/sdo/benches/README.md`](../sdo/benches/README.md).
- Python-Batch-Calls sollten nahe an Rust liegen; `python_loop_1row` zeigt FFI-Kosten.
- Flamegraph / `perf` für `learn_parallel`: [`FLAMEGRAPH.md`](FLAMEGRAPH.md).
- Ausgewertete Findings: [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md).
