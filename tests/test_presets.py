# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

import importlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
viz_server = importlib.import_module("viz_server")


class PresetSplitTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.out = Path(self.tmp.name) / "out"
        self.out.mkdir()
        self.patch = mock.patch.object(viz_server, "_OUT", self.out)
        self.patch.start()
        self.addCleanup(self.patch.stop)

    def test_run_preset_strips_algorithm_values(self) -> None:
        doc = viz_server.write_preset(
            {
                "kind": "run",
                "name": "local-trial",
                "page": "trial",
                "place": "local",
                "params": {
                    "k": "444",
                    "window": "500",
                    "weighted_observe": True,
                    "algorithm": "sdostream-c",
                    "task": "cluster",
                    "specs": {
                        "k": {
                            "include": True,
                            "mode": "range",
                            "value": "444",
                            "lo": "20",
                            "hi": "150",
                            "list": "",
                            "log": False,
                        }
                    },
                },
                "selected": ["example/demo.arff"],
                "scenario": "",
                "shards": {},
            }
        )
        self.assertEqual(doc["kind"], "run")
        self.assertNotIn("k", doc["params"])
        self.assertNotIn("weighted_observe", doc["params"])
        self.assertEqual(doc["params"]["window"], "500")
        self.assertEqual(doc["params"]["algorithm"], "sdostream-c")
        self.assertNotIn("value", doc["params"]["specs"]["k"])
        self.assertEqual(doc["params"]["specs"]["k"]["lo"], "20")
        path = self.out / ".presets" / "run" / "trial" / "local-trial.json"
        self.assertTrue(path.is_file())
        stored = json.loads(path.read_text(encoding="utf-8"))
        self.assertNotIn("k", stored["params"])

    def test_algo_preset_rejects_place(self) -> None:
        with self.assertRaises(ValueError) as raised:
            viz_server.write_preset(
                {
                    "kind": "algo",
                    "name": "found",
                    "algorithm": "sdostream-c",
                    "place": "github",
                    "values": {"k": "444"},
                    "switches": {"weighted_observe": True},
                }
            )
        self.assertIn("must not carry place", str(raised.exception))

    def test_algo_preset_keeps_only_algorithm_fields(self) -> None:
        doc = viz_server.write_preset(
            {
                "kind": "algo",
                "name": "found",
                "algorithm": "sdostream-c",
                "values": {"k": "444", "window": "500", "clustering_threshold": "1"},
                "switches": {"weighted_observe": True, "compute_ts": True},
            }
        )
        self.assertEqual(doc["kind"], "algo")
        self.assertNotIn("place", doc)
        self.assertEqual(doc["values"], {"k": "444"})
        self.assertEqual(doc["switches"], {"weighted_observe": True})
        names = viz_server.list_algo_preset_names("sdostream-c")
        self.assertEqual(names, ["found"])
        self.assertEqual(viz_server.list_algo_preset_names("dbstream"), [])

    def test_legacy_mixed_file_still_reads(self) -> None:
        folder = self.out / ".presets" / "trial"
        folder.mkdir(parents=True)
        (folder / "old.json").write_text(
            json.dumps(
                {
                    "name": "old",
                    "page": "trial",
                    "place": "github",
                    "params": {"k": "80", "window": "200", "algorithm": "sdostream-c"},
                    "selected": [],
                    "scenario": "remote-old",
                    "shards": {"file": "2"},
                }
            )
            + "\n",
            encoding="utf-8",
        )
        names = viz_server.list_run_preset_names("trial")
        self.assertIn("old", names)
        doc = viz_server.read_preset("trial", "old")
        self.assertEqual(doc["kind"], "legacy")
        self.assertEqual(doc["place"], "github")
        self.assertEqual(doc["params"]["k"], "80")
        self.assertEqual(doc["scenario"], "remote-old")

    def test_run_list_does_not_include_other_modes(self) -> None:
        viz_server.write_preset(
            {
                "kind": "run",
                "name": "search-run",
                "page": "optimizer",
                "place": "local",
                "params": {"n_trials": "20"},
                "selected": [],
            }
        )
        self.assertEqual(viz_server.list_run_preset_names("trial"), [])
        self.assertEqual(viz_server.list_run_preset_names("optimizer"), ["search-run"])


if __name__ == "__main__":
    unittest.main()
