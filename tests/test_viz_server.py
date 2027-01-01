# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

import importlib
import json
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
viz_server = importlib.import_module("viz_server")
V2_SMOKE = ROOT / "tests" / "fixtures" / "pareo" / "dashboard_v2_smoke.json"
PLACEHOLDER = re.compile(r"\{([^{}]+)\}")


def v2_smoke_body():
    defaults = {
        "k": "100",
        "x": "5",
        "rho": "0.1",
        "neutral_ratio": "1",
        "max_weight": "2",
        "observe_neutral_ratio": "1",
        "observe_max_weight": "2",
        "t": "250",
        "target_sampling_rate": "0.2",
        "outlier_ref_ratio": "5",
        "chi": "0.15",
        "zeta": "0.5",
        "e": "3",
        "chi_buffer": "1",
    }
    search = {
        "k": {"include": True, "mode": "range", "lo": "20", "hi": "150", "log": True},
        "x": {"include": True, "mode": "range", "lo": "2", "hi": "5", "log": False},
        "t": {"include": True, "mode": "range", "lo": "200", "hi": "2000", "log": True},
        "chi": {"include": True, "mode": "range", "lo": "0.005", "hi": "0.4", "log": True},
    }
    specs = {}
    for key in viz_server.PAREO_SEARCH_KEYS:
        specs[key] = search.get(key) or {"include": False, "mode": "fixed", "value": defaults[key]}
    return {
        "scenario": "dashboard_v2_smoke",
        "file": "example/smoke1/basedata_clean_1.arff",
        "objectives": [
            {"name": "h_ami", "sense": "max"},
            {"name": "elapsed_s", "sense": "min"},
        ],
        "specs": specs,
        "study": {
            "scenario_slug": "dashboard_v2_smoke",
            "scenario_seed": "11",
            "max_regions": "4",
            "trials_per_shard": "8",
            "profile": "fast",
            "runner_class": "hosted",
            "expected_trial_elapsed_s": "2",
            "trial_timeout_s": "60",
            "shard_wall_budget_s": "1800",
            "epsilon0": "0",
            "epsilon1": "0",
            "epsilon_auto": True,
            "epsilon_auto_factor": "0.5",
            "epsilon_auto_min_trials": "6",
            "epsilon_auto_max0": "0.2",
            "epsilon_auto_max1": "2",
            "sampler": "auto",
            "sampler_threshold": "8",
            "hv_scale": "fixed_after_round",
            "hv_scale_fixed_after_round": "0",
            "max_rounds": "4",
            "max_evals": "128",
            "hv_eps": "0.01",
            "hv_patience": "2",
            "seed": "0",
            "n_repeats": "5",
            "compute_ts": False,
        },
    }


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
        self.assertEqual(doc["pareto"]["hv_scale"], "fixed_after_round")
        self.assertEqual(doc["pareto"]["hv_scale_fixed_after_round"], 0)
        self.assertEqual(doc["eval"]["binary"], "__EVAL_BINARY__")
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
        self.assertNotIn("--search", args)
        self.assertNotIn("--experiment", args)
        self.assertNotIn("--glob", args)
        tokens = {token for arg in args for token in PLACEHOLDER.findall(arg)}
        allowed = {"out_dir", "seed", *viz_server.PAREO_SEARCH_KEYS}
        self.assertTrue(tokens <= allowed, tokens)
        self.assertEqual(tokens, {"out_dir", "seed"})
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
        self.assertIn("scripts/pull_pareo.sh <run-id>", notes)
        self.assertIn("lean study state", notes)
        self.assertIn("without seed reports", notes)
        self.assertIn("v2 scenario", notes)
        self.assertIn("new scenario_slug or a new out/", notes)
        self.assertNotIn("Follow-up round", [block["title"] for block in result["blocks"]])
        self.assertNotIn("read stop_recommended", notes)

    def test_dispatch_requires_confirmation(self):
        body = scenario_body()
        body["mode"] = "dispatch"
        with self.assertRaisesRegex(ValueError, "explicit confirmation"):
            viz_server.write_pareo_scenario(body)

    def test_dispatch_refuses_a_scenario_missing_on_the_remote_branch(self):
        body = scenario_body()
        body["mode"] = "dispatch"
        body["confirm_dispatch"] = True
        with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
            viz_server, "_TOKEN", "token"
        ), mock.patch.object(viz_server, "git_status_at", return_value=""), mock.patch.object(
            viz_server, "remote_pareo_scenario_sha", return_value=None
        ):
            with self.assertRaisesRegex(ValueError, "missing on"):
                viz_server.write_pareo_scenario(body)

    def test_dispatch_refuses_an_unpushed_local_commit(self):
        body = scenario_body()
        body["mode"] = "dispatch"
        body["confirm_dispatch"] = True
        with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
            viz_server, "_TOKEN", "token"
        ), mock.patch.object(viz_server, "git_status_at", return_value=""), mock.patch.object(
            viz_server, "remote_pareo_scenario_sha", return_value="remote-sha"
        ), mock.patch.object(viz_server, "local_blob_sha_at", return_value="local-sha"):
            with self.assertRaisesRegex(ValueError, "differs from the local file"):
                viz_server.write_pareo_scenario(body)

    def test_dispatch_refuses_a_running_chain(self):
        body = scenario_body()
        body["mode"] = "dispatch"
        body["confirm_dispatch"] = True
        with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
            viz_server, "_TOKEN", "token"
        ), mock.patch.object(viz_server, "git_status_at", return_value=""), mock.patch.object(
            viz_server, "require_pareo_scenario_pushed"
        ), mock.patch.object(
            viz_server,
            "require_pareo_chain_idle",
            side_effect=ValueError("a chain for dashboard_test.json is already running"),
        ):
            with self.assertRaisesRegex(ValueError, "already running"):
                viz_server.write_pareo_scenario(body)

    def test_dispatch_refuses_a_second_in_flight_start(self):
        body = scenario_body()
        body["mode"] = "dispatch"
        body["confirm_dispatch"] = True
        viz_server.claim_dispatch("pareo-round.yml:dashboard_test")
        try:
            with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
                viz_server, "_TOKEN", "token"
            ), mock.patch.object(viz_server, "git_status_at", return_value=""), mock.patch.object(
                viz_server, "require_pareo_scenario_pushed"
            ), mock.patch.object(viz_server, "require_pareo_chain_idle"):
                with self.assertRaisesRegex(ValueError, "already running"):
                    viz_server.write_pareo_scenario(body)
        finally:
            viz_server.release_dispatch("pareo-round.yml:dashboard_test")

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

    def test_hyperparameter_objective_must_be_searched(self):
        body = scenario_body()
        body["objectives"] = [
            {"name": "h_ami", "sense": "max"},
            {"name": "k", "sense": "min"},
        ]
        body["specs"]["k"] = {"include": False, "mode": "fixed", "value": "20"}
        body["specs"]["chi"] = {"include": True, "mode": "range", "lo": "0.01", "hi": "0.4"}
        with self.assertRaisesRegex(ValueError, "must be a search parameter"):
            viz_server.write_pareo_scenario(body)

    def test_v2_smoke_fixture_keeps_dashboard_contract(self):
        doc = json.loads(V2_SMOKE.read_text(encoding="utf-8"))
        self.assertEqual(doc["scenario_slug"], "dashboard_v2_smoke")
        self.assertEqual(doc["sampler"], "auto")
        self.assertEqual(doc["sampler_threshold"], 8)
        self.assertEqual(doc["pareto"]["hv_scale"], "fixed_after_round")
        self.assertEqual(doc["pareto"]["hv_scale_fixed_after_round"], 0)
        self.assertEqual(
            doc["pareto"]["epsilon_auto"],
            {"factor": 0.5, "min_trials": 6, "max": [0.2, 2.0]},
        )
        self.assertEqual(doc["eval"]["binary"], "__EVAL_BINARY__")
        self.assertNotIn("invocation", doc["eval"])
        self.assertEqual(doc["eval"]["repeat_rows"], "per_seed")
        self.assertEqual(doc["eval"]["n_repeats"], 5)
        self.assertEqual(doc["eval"]["seed_base"], 0)
        args = doc["eval"]["args"]
        self.assertEqual(args[args.index("--seed") + 1], "{seed}")
        self.assertEqual(args[args.index("--n-repeats") + 1], "1")
        self.assertEqual(args[args.index("--weighted-observe") + 1], "false")
        self.assertIn("--flat-summary", args)
        self.assertEqual(args.count("--file"), 1)
        self.assertNotIn("--search", args)
        self.assertNotIn("--experiment", args)
        self.assertNotIn("--glob", args)
        tokens = {token for arg in args for token in PLACEHOLDER.findall(arg)}
        self.assertEqual(tokens, {"out_dir", "seed"})
        self.assertEqual(doc["repeat_aggregation"]["source"], "pareo")
        self.assertEqual(
            doc["repeat_aggregation"]["per_objective"],
            {
                "h_ami": {"repeat_agg": "penalized-median", "repeat_agg_param": 0.0},
                "elapsed_s": {"repeat_agg": "mean", "repeat_agg_param": 0.0},
            },
        )

    def test_play_writes_the_v2_smoke_fixture(self):
        result = viz_server.write_pareo_scenario(v2_smoke_body())
        fixture = json.loads(V2_SMOKE.read_text(encoding="utf-8"))
        self.assertEqual(result["scenario"], fixture)
        written = json.loads((self.pareo / "ci" / "scenarios" / "dashboard_v2_smoke.json").read_text(encoding="utf-8"))
        self.assertEqual(written, fixture)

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


def eval_params(**overrides):
    params = {
        "search": "off",
        "specs": [],
        "log_scale": [],
        "seed": "0",
        "n_repeats": "1",
        "repeat_agg": "penalized-median",
        "window": "1000",
        "score_offset": "0",
        "batch_mode": "off",
        "chunk_size": "32",
        "no_viz": True,
        "viz": False,
        "reverse_warmup": False,
        "overwrite": False,
        "archive": False,
        "compute_ts": False,
        "n_trials": "2",
        "search_seed": "1",
        "metric": "ari",
        "experiment": False,
        "n_experiments": "1",
        "val_fraction": "0.5",
        "arms": [],
    }
    params.update(overrides)
    return params


def eval_body(page: str, name: str, **overrides):
    body = {
        "scenario": name,
        "mode": "draft",
        "targets": ["example/smoke1"],
        "trial_shards": 1,
        "file_shards": 1,
        "repeat_shards": 1,
        "arm_shards": 1,
        "experiment_shards": 1,
        "form": {
            "page": page,
            "targets": ["example/smoke1"],
            "params": {"k": "20"},
        },
    }
    body.update(overrides)
    return body


class EvalScenarioTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        base = Path(self.tmp.name)
        self.root = base / "sdo-eval"
        self.root.mkdir()
        self.data = base / "data"
        (self.data / "example/smoke1").mkdir(parents=True)
        (self.data / "example/smoke1/basedata_clean_1.arff").write_text("@data\n", encoding="utf-8")
        self.patches = [
            mock.patch.object(viz_server, "ROOT", self.root),
            mock.patch.object(viz_server, "_DATA", self.data),
            mock.patch.object(viz_server, "_OUT", self.root / "out"),
            mock.patch.object(viz_server, "_git_status", return_value=""),
            mock.patch.object(viz_server, "git_branch", return_value="eval/standalone"),
        ]
        for patch in self.patches:
            patch.start()

    def tearDown(self):
        for patch in reversed(self.patches):
            patch.stop()
        self.tmp.cleanup()

    def write(self, page: str, name: str, params: dict, **body_overrides):
        return viz_server.write_scenario(eval_body(page, name, **body_overrides), params)

    def test_remote_modes_write_scenario_files(self):
        cases = [
            ("trial", "smoke_trial", eval_params()),
            ("random", "smoke_random", eval_params(search="random")),
            ("optimizer", "smoke_optimizer", eval_params(search="tpe")),
            (
                "experiment",
                "smoke_experiment",
                eval_params(
                    search="random",
                    experiment=True,
                    arms=[{"name": "sdostream-c", "algorithm": "sdostream-c"}],
                ),
            ),
        ]
        for page, name, params in cases:
            with self.subTest(page):
                result = self.write(page, name, params)
                path = self.root / "ci" / "scenarios" / f"{name}.json"
                self.assertTrue(path.is_file())
                doc = json.loads(path.read_text(encoding="utf-8"))
                self.assertEqual(doc["name"], name)
                self.assertEqual(doc["form"]["page"], page)
                self.assertEqual(result["path"], f"ci/scenarios/{name}.json")
                self.assertIn("--ref eval/standalone", result["command"])

    def test_dispatch_requires_confirmation(self):
        with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
            viz_server, "_TOKEN", "token"
        ):
            with self.assertRaisesRegex(ValueError, "explicit confirmation"):
                self.write("trial", "smoke_trial", eval_params(), mode="dispatch")

    def test_dispatch_refuses_a_dirty_tree(self):
        with mock.patch.object(viz_server, "_git_status", return_value="?? ci/scenarios/smoke_trial.json"):
            with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
                viz_server, "_TOKEN", "token"
            ):
                with self.assertRaisesRegex(ValueError, "nicht committet"):
                    self.write(
                        "trial",
                        "smoke_trial",
                        eval_params(),
                        mode="dispatch",
                        confirm_dispatch=True,
                    )

    def test_dispatch_refuses_a_scenario_missing_on_the_remote_branch(self):
        with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
            viz_server, "_TOKEN", "token"
        ), mock.patch.object(viz_server, "remote_scenario_sha", return_value=None):
            with self.assertRaisesRegex(ValueError, "missing on eval/standalone"):
                self.write(
                    "random",
                    "smoke_concept_drift",
                    eval_params(search="random"),
                    mode="dispatch",
                    confirm_dispatch=True,
                )

    def test_dispatch_refuses_an_unpushed_local_commit(self):
        with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
            viz_server, "_TOKEN", "token"
        ), mock.patch.object(viz_server, "remote_scenario_sha", return_value="remote-sha"), mock.patch.object(
            viz_server, "local_blob_sha", return_value="local-sha"
        ):
            with self.assertRaisesRegex(ValueError, "differs from the local file"):
                self.write(
                    "optimizer",
                    "smoke_optimizer",
                    eval_params(search="tpe"),
                    mode="dispatch",
                    confirm_dispatch=True,
                )

    def test_dispatch_refuses_a_second_in_flight_start(self):
        viz_server.claim_dispatch("eval.yml:smoke_trial")
        try:
            with mock.patch.object(viz_server, "_DISPATCH", True), mock.patch.object(
                viz_server, "_TOKEN", "token"
            ), mock.patch.object(viz_server, "require_scenario_pushed"):
                with self.assertRaisesRegex(ValueError, "already running"):
                    self.write(
                        "trial",
                        "smoke_trial",
                        eval_params(),
                        mode="dispatch",
                        confirm_dispatch=True,
                    )
        finally:
            viz_server.release_dispatch("eval.yml:smoke_trial")


class PareoValidateSpaceTests(unittest.TestCase):
    def test_v2_smoke_fixture_passes_validate_space(self):
        binary = None
        for rel in ("target/release/pareo", "target/debug/pareo"):
            path = (ROOT / ".." / "pareo" / rel).resolve()
            if path.is_file():
                binary = path
                break
        if binary is None:
            self.skipTest("Pareo binary is missing")
        proc = subprocess.run(
            [str(binary), "validate-space", "--scenario", str(V2_SMOKE)],
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr or proc.stdout)
        self.assertIn("validate-space ok", proc.stdout)


class ReplayRunTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.out = Path(self.tmp.name) / "out"
        self.run = self.out / "remote" / "9" / "runs" / "rialto"
        self.run.mkdir(parents=True)
        (self.run / "run.json").write_text(
            json.dumps(
                {
                    "id": "rialto",
                    "kind": "run",
                    "parameters": {"k": "547", "x": "3", "e": "3", "chi_buffer": "1"},
                }
            )
            + "\n",
            encoding="utf-8",
        )
        (self.run / "scores.csv").write_text(
            "file,k,x,t,chi,zeta,rho,target_sampling_rate,neutral_ratio,max_weight,"
            "observe_neutral_ratio,observe_max_weight,outlier_ref_ratio,chi_buffer,e\n"
            "external/rialto.arff,547,3,100,0.01,0.5,0.1,0.08,0.25,2,1,2,7.48,1,3\n",
            encoding="utf-8",
        )
        self.patch = mock.patch.object(viz_server, "_OUT", self.out)
        self.patch.start()

    def tearDown(self) -> None:
        self.patch.stop()
        self.tmp.cleanup()

    def test_viz_replay_fills_missing_k_from_the_stored_run(self) -> None:
        body = {
            "viz_only": True,
            "out_dir": "remote/9/runs/rialto",
            "specs": {key: {"include": True, "mode": "fixed", "value": ""} for key in viz_server.SPEC_VALUE_KEYS},
        }
        filled = viz_server.apply_replay_run(body)
        self.assertEqual(filled["specs"]["k"]["value"], "547")
        self.assertEqual(filled["specs"]["outlier_ref_ratio"]["value"], "7.48")

    def test_search_replay_stays_on_search_csv(self) -> None:
        body = {
            "viz_only": True,
            "replay_trial": {"report_id": "remote/9/runs/rialto", "trial": "1"},
            "out_dir": "remote/9/runs/rialto",
            "specs": {"k": {"value": ""}},
        }
        self.assertIs(viz_server.apply_replay_run(body), body)


def cluster_specs() -> dict:
    values = {
        "k": "100",
        "x": "5",
        "rho": "0.1",
        "neutral_ratio": "1",
        "max_weight": "2",
        "observe_neutral_ratio": "1",
        "observe_max_weight": "2",
        "t": "250",
        "target_sampling_rate": "0.2",
        "outlier_ref_ratio": "5",
        "chi": "0.15",
        "zeta": "0.5",
        "e": "3",
        "chi_buffer": "1",
    }
    return {
        key: {"include": False, "mode": "fixed", "value": value, "lo": "", "hi": "", "list": "", "log": False}
        for key, value in values.items()
    }


def start_body(**overrides) -> dict:
    body = {
        "search": "off",
        "algorithm": "sdostream-c",
        "specs": cluster_specs(),
        "seed": "0",
        "n_repeats": "1",
        "window": "1000",
        "horizon": "1000",
        "cmm_horizon": "1000",
        "outlier_fpr": "0.01",
        "score_offset": "0",
        "chunk_size": "16",
        "batch_mode": "parallel",
        "label_outliers": True,
        "weight_labels_by_fit": True,
        "compute_ts": True,
        "weighted_sampling": True,
        "weighted_observe": False,
        "reverse_warmup": False,
        "no_viz": True,
        "viz": False,
        "overwrite": False,
        "archive": False,
        "activate": False,
        "viz_only": False,
        "repeat_agg": "penalized-median",
    }
    body.update(overrides)
    return body


class FlagAndSettingsTests(unittest.TestCase):
    def test_flag_args_forwards_horizon_fields(self) -> None:
        params = viz_server.validate_params(
            start_body(horizon="250", cmm_horizon="400", outlier_fpr="0.05")
        )
        args = viz_server.flag_args(params)
        self.assertEqual(args[args.index("--horizon") + 1], "250")
        self.assertEqual(args[args.index("--cmm-horizon") + 1], "400")
        self.assertEqual(args[args.index("--outlier-fpr") + 1], "0.05")

    def test_flag_args_defaults_horizon_fields(self) -> None:
        body = start_body()
        del body["horizon"]
        del body["cmm_horizon"]
        del body["outlier_fpr"]
        params = viz_server.validate_params(body)
        args = viz_server.flag_args(params)
        self.assertEqual(args[args.index("--horizon") + 1], "1000")
        self.assertEqual(args[args.index("--cmm-horizon") + 1], "1000")
        self.assertEqual(args[args.index("--outlier-fpr") + 1], "0.01")

    def test_settings_save_keeps_display_defaults(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        settings = root / ".dashboard.json"
        data = root / "data"
        out = root / "out"
        data.mkdir()
        with mock.patch.object(viz_server, "SETTINGS_PATH", settings), mock.patch.object(
            viz_server, "_DATA", data
        ), mock.patch.object(viz_server, "_OUT", out):
            viz_server.save_settings(
                data,
                out,
                None,
                {
                    "chart_default": "scores",
                    "log_dock": False,
                    "archive_default": True,
                    "seed": "7",
                    "n_repeats": "3",
                    "place": "github",
                },
            )
            payload = viz_server.settings_payload()
            self.assertEqual(payload["chart_default"], "scores")
            self.assertFalse(payload["log_dock"])
            self.assertTrue(payload["archive_default"])
            self.assertEqual(payload["seed"], "7")
            self.assertEqual(payload["n_repeats"], "3")
            self.assertEqual(payload["place"], "github")
            stored = json.loads(settings.read_text(encoding="utf-8"))
            self.assertEqual(stored["chart_default"], "scores")
            self.assertEqual(stored["place"], "github")

    def test_settings_save_keeps_token_when_omitted(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        settings = root / ".dashboard.json"
        data = root / "data"
        out = root / "out"
        data.mkdir()
        with mock.patch.object(viz_server, "SETTINGS_PATH", settings), mock.patch.object(
            viz_server, "_DATA", data
        ), mock.patch.object(viz_server, "_OUT", out), mock.patch.object(viz_server, "_TOKEN", ""):
            viz_server.save_settings(data, out, None, {"github_token": "secret-token"})
            viz_server.save_settings(data, out, None, {"chart_default": "scores"})
            payload = viz_server.settings_payload()
            self.assertTrue(payload["token_set"])
            stored = json.loads(settings.read_text(encoding="utf-8"))
            self.assertEqual(stored.get("github_token"), "secret-token")
            viz_server.save_settings(data, out, None, {"github_token": ""})
            self.assertFalse(viz_server.settings_payload()["token_set"])

    def test_search_range_needs_lo_below_hi(self) -> None:
        body = start_body()
        body["search"] = "random"
        body["n_trials"] = "4"
        body["search_seed"] = "0"
        body["specs"]["k"] = {"include": True, "mode": "range", "lo": "20", "hi": "20", "log": False}
        with self.assertRaises(ValueError) as raised:
            viz_server.validate_params(body)
        self.assertIn("lo must be < hi", str(raised.exception))
        body["specs"]["k"] = {"include": True, "mode": "list", "list": "100"}
        with self.assertRaises(ValueError) as raised:
            viz_server.validate_params(body)
        self.assertIn("list needs at least two values", str(raised.exception))

    def test_settings_reject_missing_optional_paths(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        missing = root / "missing-pareo"
        binary = root / "missing-eval"
        viz_server.check_optional_settings_paths("", "")
        with self.assertRaises(ValueError) as raised:
            viz_server.check_optional_settings_paths(str(missing), "")
        self.assertIn("Pareo checkout is not a directory", str(raised.exception))
        with self.assertRaises(ValueError) as raised:
            viz_server.check_optional_settings_paths("", str(binary))
        self.assertIn("eval binary is not a file", str(raised.exception))

    def test_archive_designated_run(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        out = root / "out"
        folder = out / "runs" / "demo-run"
        folder.mkdir(parents=True)
        (folder / "run.json").write_text('{"id": "demo-run", "task": "cluster"}', encoding="utf-8")
        with mock.patch.object(viz_server, "_OUT", out), mock.patch.object(viz_server, "_ensure_idle", lambda: None):
            dest = viz_server.archive_report("runs/demo-run")
            self.assertTrue(dest.startswith("archive/runs/demo-run"))
            self.assertFalse(folder.exists())
            restored = viz_server.restore_report(dest, None)
            self.assertEqual(restored, "runs/demo-run")
            self.assertTrue((out / "runs" / "demo-run" / "run.json").is_file())


if __name__ == "__main__":
    unittest.main()
