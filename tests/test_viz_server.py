import importlib
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
viz_server = importlib.import_module("viz_server")


def scenario_body(**study_overrides):
    specs = {}
    for key in viz_server.PAREO_SEARCH_KEYS:
        if key == "k":
            specs[key] = {"include": True, "mode": "range", "lo": "10", "hi": "20"}
        else:
            specs[key] = {"include": False, "mode": "fixed", "value": "1"}
    study = {
        "seed": "0",
        "n_repeats": "2",
        "compute_ts": False,
        "epsilon0": "0",
        "epsilon1": "0",
        "hv_scale": "fixed_after_round",
        "hv_scale_fixed_after_round": "0",
    }
    study.update(study_overrides)
    return {
        "scenario": "dashboard_test",
        "file": "example/smoke1/basedata_clean_1.arff",
        "objectives": [
            {"name": "h_ami", "sense": "max"},
            {"name": "elapsed_s", "sense": "min"},
        ],
        "specs": specs,
        "study": study,
    }


class PareoScenarioTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        base = Path(self.tmp.name)
        self.root = base / "sdo-eval"
        self.root.mkdir()
        self.pareo = base / "pareo"
        self.pareo.mkdir()
        self.data = base / "data"
        (self.data / "example/smoke1").mkdir(parents=True)
        (self.data / "example/smoke1/basedata_clean_1.arff").write_text("@data\n", encoding="utf-8")
        self.patches = [
            mock.patch.object(viz_server, "ROOT", self.root),
            mock.patch.object(viz_server, "_DATA", self.data),
            mock.patch.object(viz_server, "pareo_binary", return_value=None),
        ]
        for patch in self.patches:
            patch.start()

    def tearDown(self):
        for patch in reversed(self.patches):
            patch.stop()
        self.tmp.cleanup()

    def write(self, **study_overrides):
        return viz_server.write_pareo_scenario(scenario_body(**study_overrides))

    def test_defaults_write_v030_fields_and_preserve_contract(self):
        result = self.write()
        doc = result["scenario"]
        self.assertEqual(doc["sampler"], "lhs")
        self.assertEqual(doc["sampler_threshold"], 32)
        self.assertEqual(doc["eval"]["invocation"], {"mode": "single_shot", "calls_per_trial": 1})
        self.assertNotIn("epsilon_auto", doc["pareto"])
        self.assertEqual(doc["pareto"]["epsilon"], [0.0, 0.0])
        self.assertEqual(doc["eval"]["csv_columns"], ["h_ami", "elapsed_s"])
        self.assertIn("--flat-summary", doc["eval"]["args"])
        self.assertEqual(doc["eval"]["args"].count("--file"), 1)
        self.assertIn(
            "gh workflow run pareo-round.yml --ref HEAD -f scenario=dashboard_test.json -f round_index=0",
            result["commands"],
        )
        self.assertIn(
            "-f scenario=dashboard_test.json -f round_index=<k+1> -f prior_workflow_run_id=<run-id>",
            result["command"],
        )

    def test_sampler_and_threshold_are_validated(self):
        doc = self.write(sampler="auto", sampler_threshold="8")["scenario"]
        self.assertEqual(doc["sampler"], "auto")
        self.assertEqual(doc["sampler_threshold"], 8)
        with self.assertRaisesRegex(ValueError, "sampler must be"):
            self.write(sampler="bayes")
        with self.assertRaisesRegex(ValueError, "sampler-threshold must be at least 0"):
            self.write(sampler_threshold="-1")

    def test_epsilon_auto_uses_defaults_and_optional_max(self):
        doc = self.write(epsilon_auto=True)["scenario"]
        self.assertEqual(doc["pareto"]["epsilon_auto"], {"factor": 0.25, "min_trials": 5})
        doc = self.write(
            epsilon_auto=True,
            epsilon_auto_factor="0.5",
            epsilon_auto_min_trials="3",
            epsilon_auto_max0="0.1",
            epsilon_auto_max1="2",
        )["scenario"]
        self.assertEqual(
            doc["pareto"]["epsilon_auto"],
            {"factor": 0.5, "min_trials": 3, "max": [0.1, 2.0]},
        )

    def test_epsilon_auto_validation(self):
        for overrides, pattern in [
            ({"epsilon_auto_factor": "0"}, "factor must be > 0"),
            ({"epsilon_auto_factor": "nan"}, "not finite"),
            ({"epsilon_auto_min_trials": "1"}, "at least 2"),
            ({"epsilon_auto_max0": "0.1"}, "both objective values or neither"),
            ({"epsilon_auto_max0": "-0.1", "epsilon_auto_max1": "1"}, "must be ≥ 0"),
        ]:
            with self.subTest(overrides=overrides):
                with self.assertRaisesRegex(ValueError, pattern):
                    self.write(epsilon_auto=True, **overrides)


if __name__ == "__main__":
    unittest.main()
