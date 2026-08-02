"""Tests for SDOstream Python bindings."""

import numpy as np

from sdo import SDOstream


def test_starts_with_k_observers():
    s = SDOstream(k=5, x=3, t=1000.0, n_features=2, random_state=0)
    assert s.observer_count == 5


def test_first_point_finite_score():
    s = SDOstream(k=5, x=3, t=1000.0, n_features=2, random_state=0)
    scores, sampled = s.fit_predict(np.array([[0.1, 0.2]], dtype=np.float64))
    assert np.isfinite(scores[0])
    assert sampled.shape == (1,)
    assert sampled.dtype == np.bool_
    assert s.observer_count == 5


def test_observer_count_stays_k():
    s = SDOstream(k=5, x=3, t=1000.0, n_features=2, random_state=1)
    X = np.random.randn(100, 2).astype(np.float64)
    s.learn(X)
    assert s.observer_count == 5
    assert s.data_points_processed == 100


def test_learn_finite_scores():
    s = SDOstream(k=8, x=3, t=1000.0, n_features=3, random_state=2)
    X = np.random.randn(30, 3).astype(np.float64)
    scores, sampled = s.learn(X)
    assert scores.shape == (30,)
    assert sampled.shape == (30,)
    assert np.all(np.isfinite(scores))


def test_predict_without_update():
    s = SDOstream(k=6, x=3, t=1000.0, n_features=2, random_state=3)
    X = np.random.randn(20, 2).astype(np.float64)
    s.learn(X)
    p = np.array([[1.0, 1.0]], dtype=np.float64)
    a = s.predict(p)[0]
    b = s.predict(p)[0]
    assert a == b
    assert np.isfinite(a)


def test_fit_predict_with_time():
    s = SDOstream(k=4, x=2, t=500.0, n_features=2, random_state=4)
    X = np.array([[0.0, 0.0], [1.0, 1.0]], dtype=np.float64)
    times = np.array([0.0, 10.0], dtype=np.float64)
    scores, sampled = s.fit_predict(X, time=times)
    assert len(scores) == 2
    assert len(sampled) == 2


def test_getters():
    s = SDOstream(k=10, x=4, t=2000.0, n_features=2, rho=0.2, random_state=5)
    assert s.k == 10
    assert s.x == 4
    assert s.T == 2000.0
    assert s.rho == 0.2
    assert s.n_features_ == 2


def test_parallel_batch_mode():
    s = SDOstream(
        k=5,
        x=3,
        t=1000.0,
        n_features=2,
        random_state=6,
        batch_mode="parallel",
        chunk_size=8,
    )
    assert s.batch_mode_ == "parallel"
    assert s.chunk_size_ == 8
    X = np.random.randn(20, 2).astype(np.float64)
    scores, sampled = s.learn(X)
    assert scores.shape == (20,)
    assert sampled.shape == (20,)
    assert np.all(np.isfinite(scores))
    assert s.observer_count == 5


def test_initial_points_and_counts():
    k, d = 4, 2
    points = np.linspace(0.0, 1.0, k * d, dtype=np.float64).reshape(k, d)
    counts = np.array([0.1, 0.2, 0.3, 0.4], dtype=np.float64)
    s = SDOstream(
        k=k,
        x=2,
        t=500.0,
        n_features=d,
        t0=3.0,
        initial_points=points,
        initial_counts=counts,
        random_state=7,
    )
    assert s.observer_count == k
