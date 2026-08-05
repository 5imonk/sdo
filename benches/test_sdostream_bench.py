"""Python SDOstream scaling benches (pytest-benchmark).

Mirrors crates/sdostream/benches/sdostream_bench.rs scenarios.
Not on the default pytest path — run explicitly:

    pytest benches/ --benchmark-only
"""

from __future__ import annotations

import numpy as np
import pytest

from sdo import SDOstream

N = 10_000
PARAMS = [(50, 32), (200, 32)]
IDS = [f"k{k}_d{dim}" for k, dim in PARAMS]


def _data(n: int, dim: int, seed: int = 0) -> np.ndarray:
    rng = np.random.default_rng(seed)
    return rng.random((n, dim), dtype=np.float64)


def _stream(k: int, dim: int, **kwargs) -> SDOstream:
    return SDOstream(
        k=k,
        x=5,
        t=10_000.0,
        n_features=dim,
        rho=0.1,
        random_state=42,
        **kwargs,
    )


@pytest.mark.parametrize("k,dim", PARAMS, ids=IDS)
def test_bench_learn_incremental(benchmark, k, dim):
    X = _data(N, dim)

    def run():
        s = _stream(k, dim, batch_mode="incremental")
        return s.learn(X)

    benchmark(run)


@pytest.mark.parametrize("k,dim", PARAMS, ids=IDS)
def test_bench_learn_parallel(benchmark, k, dim):
    X = _data(N, dim)

    def run():
        s = _stream(k, dim, batch_mode="parallel", chunk_size=512)
        return s.learn(X)

    benchmark(run)


@pytest.mark.parametrize("k,dim", PARAMS, ids=IDS)
def test_bench_fit_predict_row_wise(benchmark, k, dim):
    X = _data(N, dim)

    def run():
        s = _stream(k, dim)
        return s.fit_predict(X, row_wise=True)

    benchmark(run)


@pytest.mark.parametrize("k,dim", PARAMS, ids=IDS)
def test_bench_python_loop_1row(benchmark, k, dim):
    """Per-row Python calls — shows FFI overhead vs batch / row_wise Rust loop."""
    X = _data(N, dim)

    def run():
        s = _stream(k, dim)
        for i in range(N):
            s.fit_predict(X[i : i + 1])

    benchmark(run)
