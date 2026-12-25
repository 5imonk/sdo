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

    def test_defaults_write_v2_fields_and_preserve_contract(self):
        result = self.write()
        doc = result["scenario"]
        self.assertEqual(doc["sampler"], "lhs")
        self.assertEqual(doc["sampler_threshold"], 32)
        self.assertNotIn("invocation", doc["eval"])
        self.assertNotIn("epsilon_auto", doc["pareto"])
        self.assertEqual(doc["pareto"]["epsilon"], [0.0, 0.0])
        self.assertEqual(doc["eval"]["csv_columns"], ["h_ami", "elapsed_s"])
        self.assertEqual(doc["eval"]["repeat_rows"], "per_seed")
        self.assertEqual(doc["eval"]["n_repeats"], 2)
        self.assertEqual(doc["eval"]["seed_base"], 0)
        self.assertEqual(
            doc["eval"]["identity"],
            {"file": "example/smoke1/basedata_clean_1.arff"},
        )
        args = doc["eval"]["args"]
        seed_at = args.index("--seed")
        self.assertEqual(args[seed_at + 1], "{seed}")
        repeats_at = args.index("--n-repeats")
        self.assertEqual(args[repeats_at + 1], "1")
        self.assertIn("--flat-summary", args)
        self.assertEqual(args.count("--file"), 1)
        self.assertEqual(
            doc["repeat_aggregation"],
            {
                "source": "pareo",
                "repeat_agg": "median",
                "repeat_agg_param": 0.5,
                "per_objective": {
                    "h_ami": {"repeat_agg": "penalized-median", "repeat_agg_param": 0.0},
                    "elapsed_s": {"repeat_agg": "mean", "repeat_agg_param": 0.0},
                },
            },
        )
        self.assertIn(
            "gh workflow run pareo-round.yml --ref HEAD -f scenario=dashboard_test.json -f round_index=0",
            result["commands"],
        )
        self.assertNotIn("auto_chain=true", result["commands"])
        round0 = next(block["text"] for block in result["blocks"] if block["title"] == "Round 0")
        self.assertIn("round_index=0", round0)
        self.assertNotIn("auto_chain", round0)
        resume = next(
            block["text"]
            for block in result["blocks"]
            if block["title"] == "Manual resume or single round"
        )
        self.assertIn(
            "-f scenario=dashboard_test.json -f round_index=<k+1> -f prior_workflow_run_id=<run-id>",
            result["command"],
        )
        self.assertIn(result["command"], resume)
        self.assertIn("-f auto_chain=false", resume)
        notes = " ".join(result["notes"])
        self.assertIn("until stop_recommended is true", notes)
        self.assertIn("only needed for a manual resume", notes)
        self.assertIn("waiting follow-up run", notes)
        self.assertIn("cancelling the running run and the pending run", notes)
        self.assertIn("-f auto_chain=false", notes)
        self.assertIn("scripts/pull_ci.sh <run-id> <round-index>", notes)
        self.assertNotIn("Follow-up round", [block["title"] for block in result["blocks"]])
        self.assertNotIn("read stop_recommended", notes)

    def test_seed_base_and_repeats_drive_v2_seed_group(self):
        doc = self.write(seed="7", n_repeats="4")["scenario"]
        self.assertEqual(doc["eval"]["seed_base"], 7)
        self.assertEqual(doc["eval"]["n_repeats"], 4)
        args = doc["eval"]["args"]
        self.assertEqual(args[args.index("--seed") + 1], "{seed}")
        self.assertEqual(args[args.index("--n-repeats") + 1], "1")
        with self.assertRaisesRegex(ValueError, "seed-base must be at least 0"):
            self.write(seed="-1")
        with self.assertRaisesRegex(ValueError, "n-repeats must be at least 1"):
            self.write(n_repeats="0")

    def test_per_objective_aggregation_uses_elapsed_mean_only(self):
        body = scenario_body()
        body["objectives"] = [
            {"name": "h_ami", "sense": "max"},
            {"name": "k", "sense": "min"},
        ]
        doc = viz_server.write_pareo_scenario(body)["scenario"]
        self.assertEqual(
            doc["repeat_aggregation"]["per_objective"],
            {
                "h_ami": {"repeat_agg": "penalized-median", "repeat_agg_param": 0.0},
                "k": {"repeat_agg": "penalized-median", "repeat_agg_param": 0.0},
            },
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
