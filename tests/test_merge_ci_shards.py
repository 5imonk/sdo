#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Shard merge writes one trial row, a full search.json, and aggregated scores."""

from __future__ import annotations

import csv
import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

from merge_ci_shards import main as merge_main  # noqa: E402
from merge_ci_shards import normalize_merged  # noqa: E402


SEARCH_HEADER = [
    "trial",
    "k",
    "n_files",
    "mean_ari",
    "std_ari",
    "median_ari",
    "min_ari",
    "max_ari",
    "kpi_ari",
    "mean_h_ami",
    "std_h_ami",
    "median_h_ami",
    "min_h_ami",
    "max_h_ami",
    "kpi_h_ami",
    "elapsed_s",
    "elapsed_min",
    "elapsed_max",
    "repeats_done",
    "repeat_pruned",
]
DETAIL_HEADER = ["trial", "seed", "k", "file", "ari", "h_ami", "elapsed_s"]


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def write_csv(path: Path, header: list[str], rows: list[dict[str, str]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=header)
        writer.writeheader()
        writer.writerows(rows)


def read_csv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle))


class MergeShardTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.shards = self.root / "shards"
        self.dest = self.root / "merged"
        self.search_id = "smoke"

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def add_shard(self, shard_id: str, trial: str, seed: str, ari: str, h_ami: str) -> None:
        shard = self.shards / f"shard-{shard_id}"
        write(shard / "shard.json", json.dumps({"id": shard_id, "status": "ok"}) + "\n")
        search = shard / "searches" / self.search_id
        write(
            search / "search.md",
            "# search\n\nmetric: `ari` · repeat-agg: `penalized-median` · repeat-agg-param: `0`\n",
        )
        write(
            search / "search.json",
            json.dumps(
                {
                    "id": self.search_id,
                    "kind": "search",
                    "trials": [{"trial": trial, "run_id": f"{self.search_id}-{trial}"}],
                },
                indent=2,
            )
            + "\n",
        )
        row = {
            "trial": trial,
            "k": "10",
            "n_files": "1",
            "mean_ari": ari,
            "std_ari": "0",
            "median_ari": ari,
            "min_ari": ari,
            "max_ari": ari,
            "kpi_ari": ari,
            "mean_h_ami": h_ami,
            "std_h_ami": "0",
            "median_h_ami": h_ami,
            "min_h_ami": h_ami,
            "max_h_ami": h_ami,
            "kpi_h_ami": h_ami,
            "elapsed_s": "1.0",
            "elapsed_min": "1.0",
            "elapsed_max": "1.0",
            "repeats_done": "1",
            "repeat_pruned": "false",
        }
        write_csv(search / "search.csv", SEARCH_HEADER, [row])
        write_csv(search / "trials.csv", SEARCH_HEADER, [row])
        write_csv(
            search / "search_detail.csv",
            DETAIL_HEADER,
            [
                {
                    "trial": trial,
                    "seed": seed,
                    "k": "10",
                    "file": "example/concept_drift.arff",
                    "ari": ari,
                    "h_ami": h_ami,
                    "elapsed_s": "1.0",
                }
            ],
        )
        run = shard / "runs" / f"{self.search_id}-{trial}"
        write(run / "run.json", json.dumps({"id": f"{self.search_id}-{trial}", "kind": "run"}) + "\n")
        write_csv(run / "scores.csv", SEARCH_HEADER, [row])
        write_csv(run / "summary.csv", SEARCH_HEADER, [row])

    def test_repeat_and_trial_shards_collapse_to_one_row(self) -> None:
        self.add_shard("t1-r1", "1", "11", "0.40", "0.50")
        self.add_shard("t1-r2", "1", "12", "0.80", "0.90")
        self.add_shard("t2-r1", "2", "11", "0.20", "0.30")
        self.add_shard("t2-r2", "2", "12", "0.60", "0.70")
        sys.argv = ["merge_ci_shards.py", str(self.shards), str(self.dest)]
        merge_main()
        search = self.dest / "searches" / self.search_id
        trials = read_csv(search / "trials.csv")
        search_rows = read_csv(search / "search.csv")
        detail = read_csv(search / "search_detail.csv")
        doc = json.loads((search / "search.json").read_text(encoding="utf-8"))
        self.assertEqual(len(trials), 2)
        self.assertEqual(len(search_rows), 2)
        self.assertEqual({row["trial"] for row in trials}, {"1", "2"})
        self.assertEqual(len(detail), 4)
        self.assertEqual({item["trial"] for item in doc["trials"]}, {"1", "2"})
        first = next(row for row in search_rows if row["trial"] == "1")
        self.assertEqual(first["repeats_done"], "2")
        self.assertEqual(first["min_ari"], "0.4")
        self.assertEqual(first["max_ari"], "0.8")
        self.assertEqual(first["min_h_ami"], "0.5")
        self.assertEqual(first["max_h_ami"], "0.9")
        scores = read_csv(self.dest / "runs" / f"{self.search_id}-1" / "scores.csv")
        self.assertEqual(len(scores), 1)
        self.assertEqual(scores[0]["repeats_done"], "2")

    def test_normalize_repairs_a_concatenated_pull(self) -> None:
        pulled = self.root / "pulled"
        search = pulled / "searches" / self.search_id
        write(
            search / "search.md",
            "# search\n\nmetric: `ari` · repeat-agg: `penalized-median` · repeat-agg-param: `0`\n",
        )
        write(
            search / "search.json",
            json.dumps(
                {
                    "id": self.search_id,
                    "kind": "search",
                    "trials": [{"trial": "1", "run_id": f"{self.search_id}-1"}],
                }
            )
            + "\n",
        )
        rows = []
        details = []
        for trial, seed, ari in (("1", "11", "0.4"), ("1", "12", "0.8"), ("2", "11", "0.2"), ("2", "12", "0.6")):
            rows.append(
                {
                    "trial": trial,
                    "k": "10",
                    "n_files": "1",
                    "mean_ari": ari,
                    "std_ari": "0",
                    "median_ari": ari,
                    "min_ari": ari,
                    "max_ari": ari,
                    "kpi_ari": ari,
                    "mean_h_ami": ari,
                    "std_h_ami": "0",
                    "median_h_ami": ari,
                    "min_h_ami": ari,
                    "max_h_ami": ari,
                    "kpi_h_ami": ari,
                    "elapsed_s": "1.0",
                    "elapsed_min": "1.0",
                    "elapsed_max": "1.0",
                    "repeats_done": "1",
                    "repeat_pruned": "false",
                }
            )
            details.append(
                {
                    "trial": trial,
                    "seed": seed,
                    "k": "10",
                    "file": "example/concept_drift.arff",
                    "ari": ari,
                    "h_ami": ari,
                    "elapsed_s": "1.0",
                }
            )
        write_csv(search / "trials.csv", SEARCH_HEADER, rows)
        write_csv(search / "search.csv", SEARCH_HEADER, rows[:2])
        write_csv(search / "search_detail.csv", DETAIL_HEADER, details)
        for trial in ("1", "2"):
            run = pulled / "runs" / f"{self.search_id}-{trial}"
            write(run / "run.json", json.dumps({"id": f"{self.search_id}-{trial}", "kind": "run"}) + "\n")
            write_csv(run / "scores.csv", SEARCH_HEADER, [row for row in rows if row["trial"] == trial])
        normalize_merged(pulled)
        self.assertEqual(len(read_csv(search / "trials.csv")), 2)
        self.assertEqual(len(read_csv(search / "search.csv")), 2)
        doc = json.loads((search / "search.json").read_text(encoding="utf-8"))
        self.assertEqual({item["trial"] for item in doc["trials"]}, {"1", "2"})
        self.assertEqual(len(read_csv(pulled / "runs" / f"{self.search_id}-1" / "scores.csv")), 1)


if __name__ == "__main__":
    unittest.main()
