"""Tests for SDOstream Python bindings."""

import numpy as np

from sdo import SDOstream


def test_first_point_zero_score():
    s = SDOstream(k=5, x=3, t=1000.0, random_state=0)
    score = s.fit_predict(np.array([[0.1, 0.2]], dtype=np.float64))[0]
    assert score == 0.0
    assert s.observer_count == 1
    assert s.last_was_sampled


def test_observer_count_bounded():
    s = SDOstream(k=5, x=3, t=1000.0, random_state=1)
    X = np.random.randn(100, 2).astype(np.float64)
    s.learn(X)
    assert s.observer_count <= 5
    assert s.data_points_processed == 100


def test_learn_finite_scores():
    s = SDOstream(k=8, x=3, t=1000.0, random_state=2)
    X = np.random.randn(30, 3).astype(np.float64)
    scores = s.learn(X)
    assert scores.shape == (30,)
    assert np.all(np.isfinite(scores))


def test_predict_without_update():
    s = SDOstream(k=6, x=3, t=1000.0, random_state=3)
    X = np.random.randn(20, 2).astype(np.float64)
    s.learn(X)
    p = np.array([[1.0, 1.0]], dtype=np.float64)
    a = s.predict(p)[0]
    b = s.predict(p)[0]
    assert a == b
    assert np.isfinite(a)


def test_fit_predict_with_time():
    s = SDOstream(k=4, x=2, t=500.0, random_state=4)
    X = np.array([[0.0, 0.0], [1.0, 1.0]], dtype=np.float64)
    times = np.array([0.0, 10.0], dtype=np.float64)
    scores = s.fit_predict(X, time=times)
    assert len(scores) == 2


def test_getters():
    s = SDOstream(k=10, x=4, t=2000.0, rho=0.2, random_state=5)
    assert s.k == 10
    assert s.x == 4
    assert s.T == 2000.0
    assert s.rho == 0.2


def test_parallel_batch_mode():
    s = SDOstream(k=5, x=3, t=1000.0, random_state=6, batch_mode="parallel", chunk_size=8)
    assert s.batch_mode_ == "parallel"
    assert s.chunk_size_ == 8
    X = np.random.randn(20, 2).astype(np.float64)
    scores = s.learn(X)
    assert scores.shape == (20,)
    assert np.all(np.isfinite(scores))
