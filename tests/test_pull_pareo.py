# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

import csv
import importlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
pull_pareo = importlib.import_module("pull_pareo")
viz_server = importlib.import_module("viz_server")


class PullPareoHelpers(unittest.TestCase):
    def test_detect_round_from_artifacts(self):
        names = ["pareo-plan-0", "pareo-state-round-2", "trials-round-2-shard-0"]
        self.assertEqual(pull_pareo.detect_round(names, None), 2)
        self.assertEqual(pull_pareo.detect_round(names, 2), 2)
        with self.assertRaises(SystemExit):
            pull_pareo.detect_round(names, 1)

    def test_parse_title(self):
        self.assertEqual(pull_pareo.parse_title("pareo concept_drift.json r0"), ("concept_drift.json", 0))
        self.assertIsNone(pull_pareo.parse_title("eval smoke"))

    def test_prior_runs_keep_latest_success_up_to_target(self):
        runs = [
            {
                "databaseId": 10,
                "displayTitle": "pareo concept_drift.json r0",
                "conclusion": "success",
                "createdAt": "2026-12-27T10:00:00Z",
            },
            {
                "databaseId": 11,
                "displayTitle": "pareo concept_drift.json r0",
                "conclusion": "cancelled",
                "createdAt": "2026-12-27T11:00:00Z",
            },
            {
                "databaseId": 12,
                "displayTitle": "pareo concept_drift.json r1",
                "conclusion": "success",
                "createdAt": "2026-12-27T12:00:00Z",
            },
            {
                "databaseId": 13,
                "displayTitle": "pareo other.json r0",
                "conclusion": "success",
                "createdAt": "2026-12-27T09:00:00Z",
            },
        ]
        chosen = pull_pareo.prior_runs(
            runs,
            scenario="concept_drift.json",
            last_round=1,
            target_id=12,
            target_created="2026-12-27T12:00:00Z",
        )
        self.assertEqual(chosen, [(10, 0), (12, 1)])

    def test_flatten_nested_artifact_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp)
            nested = dest / "pareo-state-round-0" / "global"
            nested.mkdir(parents=True)
            (nested / "archive.csv").write_text("run_id\n", encoding="utf-8")
            pull_pareo.flatten_state(dest)
            self.assertTrue((dest / "global" / "archive.csv").is_file())
            self.assertFalse((dest / "pareo-state-round-0").exists())

    def test_merge_later_round_overwrites_global(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dest = root / "dest"
            later = root / "later"
            (dest / "global").mkdir(parents=True)
            (dest / "round-0").mkdir()
            (dest / "global" / "archive.csv").write_text("round0\n", encoding="utf-8")
            (dest / "round-0" / "merge_meta.json").write_text("{}", encoding="utf-8")
            (later / "global").mkdir(parents=True)
            (later / "round-1").mkdir()
            (later / "global" / "archive.csv").write_text("round1\n", encoding="utf-8")
            (later / "round-1" / "merge_meta.json").write_text("{}", encoding="utf-8")
            pull_pareo.merge_state(later, dest)
            self.assertEqual((dest / "global" / "archive.csv").read_text(encoding="utf-8"), "round1\n")
            self.assertTrue((dest / "round-0" / "merge_meta.json").is_file())
            self.assertTrue((dest / "round-1" / "merge_meta.json").is_file())

    def test_download_state_stages_before_merge(self):
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / "dest"
            dest.mkdir()
            (dest / "global").mkdir()
            (dest / "global" / "archive.csv").write_text("round0\n", encoding="utf-8")

            def fake_gh(args):
                staging = Path(args[args.index("--dir") + 1])
                self.assertNotEqual(staging, dest)
                (staging / "global").mkdir()
                (staging / "round-1").mkdir()
                (staging / "global" / "archive.csv").write_text("round1\n", encoding="utf-8")
                (staging / "round-1" / "merge_meta.json").write_text("{}", encoding="utf-8")
                return ""

            with mock.patch.object(pull_pareo, "run_gh", side_effect=fake_gh):
                pull_pareo.download_state(12, 1, dest, "5imonk/pareo")
            self.assertEqual((dest / "global" / "archive.csv").read_text(encoding="utf-8"), "round1\n")
            self.assertTrue((dest / "round-1" / "merge_meta.json").is_file())


class PareoStudyListTests(unittest.TestCase):
    def test_lists_pulled_study_from_out_pareo(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            study = root / "out" / "pareo" / "52107035919"
            (study / "global").mkdir(parents=True)
            (study / "round-0").mkdir()
            (study / "global" / "pareto_front_latest.csv").write_text(
                "run_id,round_index,region_id,lineage_id,shard_index,param_hash,status,h_ami,elapsed_s\n"
                "a,0,r0,l0,0,h,ok,0.4,1.2\n",
                encoding="utf-8",
            )
            (study / "global" / "archive.csv").write_text(
                "run_id,round_index,region_id,lineage_id,shard_index,param_hash,status,h_ami,elapsed_s\n"
                "a,0,r0,l0,0,h,ok,0.4,1.2\n",
                encoding="utf-8",
            )
            (study / "global" / "archive_meta.json").write_text(
                json.dumps(
                    {
                        "scenario_slug": "concept_drift",
                        "hv_bounds_min": [0.0, -2.0],
                        "hv_bounds_max": [0.9, -1.0],
                    }
                ),
                encoding="utf-8",
            )
            (study / "round-0" / "merge_meta.json").write_text(
                json.dumps(
                    {
                        "hv": 0.12,
                        "stop_recommended": True,
                        "stop_reasons": ["max_evals"],
                        "n_ok": 128,
                        "pareto_epsilon": [0.0, 0.0],
                        "epsilon_auto_active": False,
                    }
                ),
                encoding="utf-8",
            )
            (study / "round-0" / "regions.csv").write_text("region_id,outcome\nr0,Neutral\n", encoding="utf-8")
            (study / "round-0" / "trials.csv").write_text("run_id,status\na,ok\n", encoding="utf-8")
            (study / "pull_meta.json").write_text(
                json.dumps({"scenario": "concept_drift.json", "run_id": "52107035919"}),
                encoding="utf-8",
            )
            with mock.patch.object(viz_server, "ROOT", root), mock.patch.object(
                viz_server, "_OUT", root / "out"
            ):
                studies = viz_server.list_pareo_studies()
        self.assertEqual(len(studies), 1)
        item = studies[0]
        self.assertEqual(item["id"], "out/pareo/52107035919")
        self.assertEqual(item["front"], "out/pareo/52107035919/global/pareto_front_latest.csv")
        self.assertEqual(item["archive"], "out/pareo/52107035919/global/archive.csv")
        self.assertEqual(item["regions"], "out/pareo/52107035919/round-0/regions.csv")
        self.assertEqual(item["objectives"], ["h_ami", "elapsed_s"])
        self.assertEqual(item["objective_senses"], ["max", "min"])
        self.assertEqual(item["pareto_epsilon"], [0.0, 0.0])
        self.assertFalse(item["epsilon_auto_active"])
        self.assertEqual(item["hv_history"], [{"round": 0, "hv": 0.12}])
        self.assertIn("max_evals", item["stop"])
        self.assertIn("recommended", item["stop"])
        self.assertFalse(item["has_runs"])
        self.assertEqual(item["open_runs"], {})
        self.assertIn("concept_drift.json", item["label"])

    def test_local_trial_opens_only_when_run_json_is_present(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            study = root / "out" / "pareo" / "local-study"
            (study / "global").mkdir(parents=True)
            (study / "round-0").mkdir()
            rows = [
                {
                    "run_id": "round-uuid",
                    "round_index": "0",
                    "shard_index": "0",
                    "param_hash": "hash-open",
                    "status": "ok",
                    "h_ami": "0.4",
                    "elapsed_s": "1.2",
                    "params_json": json.dumps({"k": "20"}),
                },
                {
                    "run_id": "round-uuid",
                    "round_index": "0",
                    "shard_index": "0",
                    "param_hash": "hash-closed",
                    "status": "ok",
                    "h_ami": "0.3",
                    "elapsed_s": "1.4",
                    "params_json": json.dumps({"k": "30"}),
                },
            ]
            for name in ("pareto_front_latest.csv", "archive.csv"):
                with (study / "global" / name).open("w", encoding="utf-8", newline="") as handle:
                    writer = csv.DictWriter(handle, fieldnames=list(rows[0]))
                    writer.writeheader()
                    writer.writerows(rows)
            (study / "round-0" / "merge_meta.json").write_text("{}", encoding="utf-8")
            run = study / "round-0" / "shard-0" / "trial-0" / "seed-0" / "runs" / "eval-20"
            run.mkdir(parents=True)
            (run / "run.json").write_text(
                json.dumps({"id": "eval-20", "kind": "run", "parameters": {"k": "20"}}),
                encoding="utf-8",
            )
            (run / "scores.csv").write_text("k\n20\n", encoding="utf-8")
            with mock.patch.object(viz_server, "ROOT", root), mock.patch.object(
                viz_server, "_OUT", root / "out"
            ):
                studies = viz_server.list_pareo_studies()
        self.assertEqual(len(studies), 1)
        item = studies[0]
        self.assertTrue(item["has_runs"])
        self.assertEqual(
            item["open_runs"],
            {"hash-open": "pareo/local-study/round-0/shard-0/trial-0/seed-0/runs/eval-20"},
        )
        self.assertNotIn("hash-closed", item["open_runs"])


if __name__ == "__main__":
    unittest.main()
