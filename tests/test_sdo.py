import numpy as np
import pytest

from sdo import SDO


def toy_dataset():
  """Tight cluster plus one far point."""
  cluster = np.random.default_rng(0).normal(size=(20, 4))
  outlier = np.array([[50.0, 50.0, 50.0, 50.0]])
  return np.vstack([cluster, outlier])


def test_fit_returns_scores():
  X = toy_dataset()
  det = SDO(k=8, x=3, n_features=4, rho=0.3, random_state=42)
  scores = det.fit(X)
  assert scores.shape == (X.shape[0],)
  assert scores.dtype == np.float64


def test_outlier_scores_higher():
  X = toy_dataset()
  det = SDO(k=10, x=3, n_features=4, rho=0.3, random_state=7)
  scores = det.fit(X)
  assert scores[-1] > np.median(scores[:-1])


def test_random_state_reproducible():
  X = toy_dataset()
  s1 = SDO(k=8, x=3, n_features=4, rho=0.25, random_state=99).fit(X)
  s2 = SDO(k=8, x=3, n_features=4, rho=0.25, random_state=99).fit(X)
  np.testing.assert_allclose(s1, s2)


def test_predict_after_fit():
  X = toy_dataset()
  det = SDO(k=10, x=3, n_features=4, rho=0.3, random_state=1)
  train_scores = det.fit(X)
  pred_scores = det.predict(X)
  np.testing.assert_allclose(train_scores, pred_scores)


def test_requires_contiguous():
  X = np.asfortranarray(toy_dataset())
  det = SDO(k=5, x=2, n_features=4, rho=0.2)
  with pytest.raises(ValueError, match="C-contiguous"):
    det.fit(X)


def test_feature_mismatch():
  X = toy_dataset()
  det = SDO(k=5, x=2, n_features=3, rho=0.2)
  with pytest.raises(ValueError, match="n_features"):
    det.fit(X)


def test_higher_rho_fewer_active_observers():
  X = toy_dataset()
  low = SDO(k=12, x=3, n_features=4, rho=0.1, random_state=0)
  high = SDO(k=12, x=3, n_features=4, rho=0.5, random_state=0)
  low.fit(X)
  high.fit(X)
  assert low.n_observers_ == high.n_observers_ == 12
  assert high.n_active_observers_ <= low.n_active_observers_
  assert low.observation_counts_.shape == (12,)
  assert low.threshold_observer_index_ is not None


def test_rho_zero_all_active():
  X = toy_dataset()
  det = SDO(k=8, x=3, n_features=4, rho=0.0, random_state=0)
  det.fit(X)
  assert det.n_active_observers_ == 8
  assert det.threshold_observer_index_ is None


def test_not_fitted_errors():
  X = toy_dataset()
  det = SDO(k=5, x=2, n_features=4, rho=0.2)
  with pytest.raises(RuntimeError, match="not fitted"):
    det.predict(X)
