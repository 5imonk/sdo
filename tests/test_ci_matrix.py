#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Smoke the eval matrix builder on the committed scenarios."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

import ci_matrix  # noqa: E402

SCENARIOS = ROOT / "ci" / "scenarios"


class MatrixSmokeTests(unittest.TestCase):
    def load(self, name: str) -> dict:
        return ci_matrix.load_scenario(SCENARIOS / name)

    def test_committed_scenarios_stay_within_the_job_cap(self) -> None:
        for path in sorted(SCENARIOS.glob("*.json")):
            with self.subTest(path.name):
                doc = ci_matrix.load_scenario(path)
                matrix = ci_matrix.matrix_for(doc)
                self.assertGreaterEqual(len(matrix["include"]), 1)
                self.assertLessEqual(len(matrix["include"]), 256)

    def test_tpe_keeps_the_trial_loop_on_one_runner(self) -> None:
        doc = self.load("rialto.json")
        matrix = ci_matrix.matrix_for(doc)
        self.assertTrue(all(cell["trial_shards"] == 1 for cell in matrix["include"]))
        self.assertTrue(all(cell["repeat_shards"] == 1 for cell in matrix["include"]))

    def test_random_search_can_split_trials(self) -> None:
        doc = self.load("skab_analysis.json")
        matrix = ci_matrix.matrix_for(doc)
        self.assertEqual(matrix["include"][0]["trial_shards"], 5)
        self.assertGreater(len(matrix["include"]), 5)

    def test_smoke_experiment_matrix_matches_the_committed_split(self) -> None:
        doc = self.load("smoke.json")
        matrix = ci_matrix.matrix_for(doc)
        self.assertEqual(len(matrix["include"]), 40)
        self.assertEqual(matrix["include"][0]["id"], "c0-t1-f1-r1-a1-e1")

    def test_psm_scenario_builds_a_matrix_without_the_manifest(self) -> None:
        doc = {
            "kind": "run",
            "args": ["--file", "external/psm.arff"],
            "form": {"targets": ["external/psm.arff"]},
        }
        matrix = ci_matrix.matrix_for(doc)
        self.assertEqual(len(matrix["include"]), 1)
        self.assertEqual(matrix["include"][0]["id"], "c0-t1-f1-r1-a1-e1")

    def test_missing_scenario_is_a_clear_error(self) -> None:
        missing = SCENARIOS / "does-not-exist.json"
        self.assertFalse(missing.is_file())
        with self.assertRaises(SystemExit) as raised:
            ci_matrix.load_scenario(missing)
        self.assertIn("scenario is missing on this ref", str(raised.exception))

    def test_eval_workflow_prepares_data_once(self) -> None:
        text = (ROOT / ".github" / "workflows" / "eval.yml").read_text(encoding="utf-8")
        self.assertIn("prepare-data:", text)
        self.assertIn("scripts/ci_prepare_data.py describe", text)
        self.assertIn("scripts/ci_prepare_data.py check", text)
        self.assertNotIn("providers/fetch.py", text.split("shard:")[1].split("merge:")[0])
        self.assertIn("needs: [prepare, prepare-data]", text)


if __name__ == "__main__":
    unittest.main()
