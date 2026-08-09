# Benchmarks (`sdostream`)

## Zweck

Criterion- und Python-Benchmarks für **SDOstream**. Performance-Smoke, kein CI-Gate / kein Regression-Gate.

## Rust (`sdostream_bench.rs`)

| Gruppe | Beschreibung |
|--------|----------------|
| `learn_chunk_size` | Parallel-`learn` mit Sweep über `chunk_size` |
| `learn_chunk_tree` | Parallel-`learn`: Strategy × `k` × `dim` × `chunk_size` |
| `fit_predict_row` | Alle `n` Zeilen sequentiell mit `fit_predict` |
| `learn_incremental` / `learn_parallel` | Batch-`learn` |

Parameter-Raster: `(k, dim)` ∈ {(50, 32), (200, 32)}, `n = 10_000`, `x = 5`, `t = 10_000`, `rho = 0.1`, `seed = 42`.  
`learn_chunk_tree`: `k ∈ {50, 200, 500}`, `dim ∈ {8, 128}`; Strategien `live` / `active` / `active_full_rebuild`; gleiche `chunk_size`-Werte wie `learn_chunk_size` (126 Cases).

Nach dem Lauf schreibt der Bench eine TSV-Zusammenfassung nach  
[`benches/learn_chunk_tree_results.tsv`](learn_chunk_tree_results.tsv) (gitignored; aus Criterion `estimates.json`).

```bash
cargo bench -p sdostream

# Nur eine Gruppe / Filter
cargo bench -p sdostream -- fit_predict
cargo bench -p sdostream -- learn_chunk_tree
cargo bench -p sdostream -- learn_chunk_tree/live_k50_d8
cargo bench -p sdostream -- learn_chunk_tree/active_k500_d128

# HTML-Report
# → target/criterion/report/index.html
# TSV (learn_chunk_tree)
# → crates/sdostream/benches/learn_chunk_tree_results.tsv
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
