#!/usr/bin/env python3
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
        self.assertTrue(str(item["search"]).endswith("trials.csv"))
        self.assertTrue((self.search / "search_detail.csv").is_file())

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


if __name__ == "__main__":
    unittest.main()
