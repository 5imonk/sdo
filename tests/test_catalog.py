#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Catalog paths for search trials, active marker, scatter, and remote runs."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

from catalog import list_catalog  # noqa: E402


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def write_json(path: Path, doc: dict) -> None:
    write(path, json.dumps(doc, indent=2) + "\n")


class CatalogSearchTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.out = Path(self.tmp.name) / "out"
        self.repo = Path(self.tmp.name)
        self.search = self.out / "searches" / "search-demo"
        write_json(
            self.search / "search.json",
            {
                "id": "search-demo",
                "kind": "search",
                "task": "cluster",
                "algorithm": "sdostream-c",
                "dataset": "example/concept_drift.arff",
                "place": "local",
                "method": "random",
                "metric": "h-ami",
                "status": "ok",
                "trials": [
                    {"trial": "94", "run_id": "search-demo-94"},
                    {"trial": "39", "run_id": "search-demo-39"},
                ],
            },
        )
        write(self.search / "trials.csv", "trial,kpi_h_ami,elapsed_s\n94,0.94,1.0\n39,0.93,0.5\n")
        write(self.search / "search.csv", "trial,kpi_h_ami,elapsed_s\n94,0.94,1.0\n39,0.93,0.5\n")
        write(
            self.search / "search_detail.csv",
            "trial,seed,file,ari,h_ami,elapsed_s\n94,1,example/concept_drift.arff,0.56,0.94,1.0\n",
        )
        for trial, run_id in (("94", "search-demo-94"), ("39", "search-demo-39")):
            run = self.out / "runs" / run_id
            write_json(run / "run.json", {"id": run_id, "kind": "run", "algorithm": "sdostream-c"})
            write(run / "scores.csv", f"trial,kpi_h_ami\n{trial},0.9\n")

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def search_item(self) -> dict:
        items = [item for item in list_catalog(self.out, self.repo) if item["kind"] == "search"]
        self.assertEqual(len(items), 1)
        return items[0]

    def test_trials_csv_keeps_detail_beside_the_search(self) -> None:
        item = self.search_item()
        self.assertTrue(str(item["search"]).endswith("search.csv"))
        self.assertTrue((self.search / "search_detail.csv").is_file())

    def test_search_trial_runs_stay_out_of_the_report_list(self) -> None:
        einzel = self.out / "runs" / "run-einzel"
        write_json(einzel / "run.json", {"id": "run-einzel", "kind": "run", "algorithm": "sdostream-c"})
        write(einzel / "scores.csv", "trial,kpi_ari\n1,0.4\n")
        items = list_catalog(self.out, self.repo)
        ids = {item["id"] for item in items}
        self.assertIn("searches/search-demo", ids)
        self.assertIn("runs/run-einzel", ids)
        self.assertNotIn("runs/search-demo-94", ids)
        self.assertNotIn("runs/search-demo-39", ids)
        trial = self.search / "trials" / "trial-94"
        write_json(trial / "run.json", {"id": "trial-94", "kind": "run", "algorithm": "sdostream-c"})
        write(trial / "scores.csv", "trial,kpi_ari\n94,0.4\n")
        ids = {item["id"] for item in list_catalog(self.out, self.repo)}
        self.assertNotIn("searches/search-demo/trials/trial-94", ids)

    def test_incomplete_search_json_takes_trials_from_the_table(self) -> None:
        write_json(
            self.search / "search.json",
            {
                "id": "search-demo",
                "kind": "search",
                "dataset": "example/concept_drift.arff",
                "algorithm": "sdostream-c",
                "method": "random",
                "metric": "h-ami",
                "trials": [{"trial": "94", "run_id": "search-demo-94"}],
            },
        )
        item = self.search_item()
        self.assertEqual({row["trial"] for row in item["trials"]}, {"94", "39"})

    def test_active_trial_reads_the_marker(self) -> None:
        write(self.search / ".active-trial", "39\n")
        item = self.search_item()
        self.assertEqual(item["active_trial"], "39")
        self.assertIn("search-demo-39", item["summary"])

    def test_scatter_in_the_trial_folder_stays_on_the_trial(self) -> None:
        trial = self.search / "trials" / "trial-94"
        write(trial / "concept_drift_scatter.html", "<html></html>\n")
        write(trial / "horizon.csv", "file,end,ari\nexample/concept_drift.arff,1000,0.5\n")
        item = self.search_item()
        hit = next(row for row in item["trials"] if row["trial"] == "94")
        self.assertTrue(any(path.endswith("concept_drift_scatter.html") for path in hit["scatters"]))
        self.assertTrue(str(hit["horizon"]).endswith("horizon.csv"))
        self.assertIn("search-demo-94", hit["summary"])

    def test_replay_keeps_horizon_block_length(self) -> None:
        run = self.out / "runs" / "search-demo-94"
        write_json(
            run / "run.json",
            {
                "id": "search-demo-94",
                "kind": "run",
                "algorithm": "sdostream-c",
                "parameters": {"horizon": 250, "cmm_horizon": 400},
            },
        )
        trial = self.search / "trials" / "trial-94"
        write(trial / "horizon.csv", "file,end,ari\nexample/concept_drift.arff,250,0.5\n")
        item = self.search_item()
        hit = next(row for row in item["trials"] if row["trial"] == "94")
        self.assertTrue(str(hit["horizon"]).endswith("horizon.csv"))
        self.assertEqual(str(item["replay"]["horizon"]), "250")
        self.assertEqual(str(item["replay"]["cmm_horizon"]), "400")

    def test_remote_search_reads_sibling_runs(self) -> None:
        remote = self.out / "remote" / "5199" / "searches" / "smoke"
        write_json(
            remote / "search.json",
            {
                "id": "smoke",
                "kind": "search",
                "dataset": "example/concept_drift.arff",
                "algorithm": "sdostream-c",
                "method": "random",
                "metric": "ari",
                "trials": [{"trial": "7", "run_id": "smoke-7"}],
            },
        )
        write(remote / "trials.csv", "trial,kpi_ari\n7,0.5\n")
        run = self.out / "remote" / "5199" / "runs" / "smoke-7"
        write_json(run / "run.json", {"id": "smoke-7", "kind": "run"})
        write(run / "scores.csv", "trial,kpi_ari\n7,0.5\n")
        items = [
            item
            for item in list_catalog(self.out, self.repo)
            if item["id"] == "remote/5199/searches/smoke"
        ]
        self.assertEqual(len(items), 1)
        self.assertIn("remote/5199/runs/smoke-7", items[0]["trials"][0]["summary"])
        trial = remote / "trials" / "trial-7"
        write_json(trial / "run.json", {"id": "trial-7", "kind": "run"})
        write(trial / "scores.csv", "trial,kpi_ari\n7,0.5\n")
        ids = {item["id"] for item in list_catalog(self.out, self.repo)}
        self.assertNotIn("remote/5199/searches/smoke/trials/trial-7", ids)

    def test_pulled_copy_stays_behind_the_remote_tree(self) -> None:
        remote = self.out / "remote" / "5200" / "searches" / "smoke"
        write_json(
            remote / "search.json",
            {
                "id": "smoke",
                "kind": "search",
                "dataset": "example/concept_drift.arff",
                "algorithm": "sdostream-c",
                "method": "random",
                "metric": "ari",
                "trials": [{"trial": "7", "run_id": "smoke-7"}],
            },
        )
        write(remote / "search.csv", "trial,kpi_ari\n7,0.5\n")
        copy = self.out / "searches" / "5200" / "searches" / "smoke"
        write_json(copy / "search.json", {"id": "smoke", "kind": "search", "trials": [{"trial": "7"}]})
        write(copy / "search.csv", "trial,kpi_ari\n7,0.5\n")
        ids = {item["id"] for item in list_catalog(self.out, self.repo)}
        self.assertIn("remote/5200/searches/smoke", ids)
        self.assertNotIn("searches/5200/searches/smoke", ids)


class CatalogRunTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.out = Path(self.tmp.name) / "out"
        self.repo = Path(self.tmp.name)
        self.run = self.out / "remote" / "9" / "runs" / "rialto"
        write_json(
            self.run / "run.json",
            {
                "id": "rialto",
                "kind": "run",
                "algorithm": "sdostream-c",
                "dataset": "external/rialto.arff",
                "parameters": {"k": "547", "x": "3"},
            },
        )
        write(
            self.run / "scores.csv",
            "file,k,x,outlier_ref_ratio,chi_buffer,e\nexternal/rialto.arff,547,3,7.48,1,3\n",
        )

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def run_item(self) -> dict:
        items = [item for item in list_catalog(self.out, self.repo) if item["kind"] == "run"]
        self.assertEqual(len(items), 1)
        return items[0]

    def test_designated_run_trial_keeps_score_hyperparameters(self) -> None:
        trial = self.run_item()["trials"][0]
        self.assertEqual(trial["trial"], "1")
        self.assertEqual(trial["k"], "547")
        self.assertEqual(trial["outlier_ref_ratio"], "7.48")
        self.assertEqual(self.run_item()["replay"]["k"], "547")

    def test_designated_run_reads_scatter_from_trial_folder(self) -> None:
        trial = self.run / "trials" / "trial-1"
        write(trial / "rialto_scatter.html", "<html></html>\n")
        item = self.run_item()
        self.assertTrue(any(path.endswith("rialto_scatter.html") for path in item["trials"][0]["scatters"]))
        self.assertTrue(any(path.endswith("rialto_scatter.html") for path in item["scatters"]))


if __name__ == "__main__":
    unittest.main()
