#!/usr/bin/env python3
# Copyright (C) 2024-2026 Simon Konzett
# SPDX-License-Identifier: LGPL-3.0-only

"""Smoke the eval prepare-data helper against scenario paths and cuts."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

import ci_prepare_data as prep  # noqa: E402

FIXTURE = Path(__file__).resolve().parent / "fixtures" / "sdo_data_manifest.toml"


def write_json(path: Path, doc: dict) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    return path


def touch_arff(path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("@data\n", encoding="utf-8")


def write_data_tree(root: Path, *, manifest: bool = True) -> Path:
    data = root / "data"
    data.mkdir(parents=True, exist_ok=True)
    if manifest:
        dest = data / "providers" / "manifest.toml"
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(FIXTURE.read_text(encoding="utf-8"), encoding="utf-8")
    return data


def file_doc(path: str) -> dict:
    return {"args": ["--file", path], "form": {"targets": [path]}}


class PrepareDataTests(unittest.TestCase):
    def test_missing_scenario_is_a_clear_error(self) -> None:
        missing = ROOT / "ci" / "scenarios" / "does-not-exist.json"
        with self.assertRaises(SystemExit) as raised:
            prep.load_scenario(missing)
        self.assertIn("scenario is missing on this ref", str(raised.exception))
        self.assertIn("eval/standalone", str(raised.exception))

    def test_file_selector_needs_no_fetch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = Path(tmp) / "data"
            touch_arff(data / "example" / "concept_drift.arff")
            doc = {
                "args": ["--file", "example/concept_drift.arff"],
                "form": {"targets": ["example/concept_drift.arff"]},
            }
            resolved = prep.resolve_dataset(doc, data, required=True)
            self.assertFalse(resolved["need_external"])
            self.assertEqual(resolved["paths"], ["example/concept_drift.arff"])
            prep.check_files(resolved["paths"], data)

    def test_glob_and_folder_expand_against_the_checkout(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = Path(tmp) / "data"
            touch_arff(data / "example" / "smoke1" / "basedata_clean_1.arff")
            touch_arff(data / "example" / "smoke2" / "basedata_clean_2.arff")
            touch_arff(data / "example" / "smoke2" / "basedata_clean_3.arff")
            doc = {
                "commands": [
                    ["--glob", "example/smoke1/*.arff"],
                    ["--glob", "example/smoke2/*.arff"],
                ],
                "form": {"targets": ["example/smoke1", "example/smoke2"]},
            }
            resolved = prep.resolve_dataset(doc, data, required=True)
            self.assertEqual(
                resolved["paths"],
                [
                    "example/smoke1/basedata_clean_1.arff",
                    "example/smoke2/basedata_clean_2.arff",
                    "example/smoke2/basedata_clean_3.arff",
                ],
            )

    def test_example_committed_scenario_needs_no_external(self) -> None:
        doc = prep.load_scenario(ROOT / "ci" / "scenarios" / "smoke.json")
        resolved = prep.resolve_dataset(doc, None)
        self.assertFalse(resolved["need_external"])
        self.assertEqual(resolved["providers"], [])

    def test_rialto_maps_to_rialto_provider(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = write_data_tree(Path(tmp))
            doc = prep.load_scenario(ROOT / "ci" / "scenarios" / "rialto.json")
            resolved = prep.resolve_dataset(doc, data)
            self.assertTrue(resolved["need_external"])
            self.assertEqual(resolved["providers"], ["rialto"])

    def test_skab_glob_maps_to_skab_provider(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = write_data_tree(Path(tmp))
            doc = prep.load_scenario(ROOT / "ci" / "scenarios" / "skab_analysis.json")
            resolved = prep.resolve_dataset(doc, data)
            self.assertTrue(resolved["need_external"])
            self.assertEqual(resolved["providers"], ["skab"])

    def test_wide_external_glob_is_rejected(self) -> None:
        doc = {"args": ["--glob", "external/*.arff"]}
        with self.assertRaises(SystemExit) as raised:
            prep.resolve_dataset(doc, None)
        self.assertIn("too wide", str(raised.exception))

    def test_missing_cut_fails_check(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = write_data_tree(Path(tmp))
            doc = {"args": ["--file", "external/rialto.arff"]}
            with self.assertRaises(SystemExit) as raised:
                prep.resolve_dataset(doc, data, required=True)
            self.assertIn("Dataset file missing", str(raised.exception))

    def test_stage_copies_external_cuts(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data = write_data_tree(root)
            touch_arff(data / "external" / "rialto.arff")
            scenario = write_json(
                root / "rialto.json",
                {"args": ["--file", "external/rialto.arff"]},
            )
            out = root / "cuts"
            prep.main(
                [
                    "stage",
                    "--scenario",
                    str(scenario),
                    "--data-dir",
                    str(data),
                    "--out",
                    str(out),
                ]
            )
            self.assertTrue((out / "external" / "rialto.arff").is_file())

    def test_parent_traversal_is_rejected(self) -> None:
        with self.assertRaises(SystemExit):
            prep.normalize_path("example/../secret.arff")

    def test_missing_manifest_is_a_clear_error(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = write_data_tree(Path(tmp), manifest=False)
            with self.assertRaises(SystemExit) as raised:
                prep.resolve_dataset(file_doc("external/rialto.arff"), data)
            self.assertIn("manifest is missing", str(raised.exception))

    def test_flat_cut_does_not_claim_unlisted_siblings(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = write_data_tree(Path(tmp))
            with self.assertRaises(SystemExit) as raised:
                prep.resolve_dataset(file_doc("external/not-rialto.arff"), data)
            self.assertIn("unknown external path", str(raised.exception))

    def _assert_provider(self, path: str, provider: str) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = write_data_tree(Path(tmp))
            resolved = prep.resolve_dataset(file_doc(path), data)
            self.assertTrue(resolved["need_external"])
            self.assertEqual(resolved["providers"], [provider])

    def test_covertype_cluster_maps_to_sesame(self) -> None:
        self._assert_provider("external/covertype_cluster.arff", "sesame")

    def test_sensor_clean_maps_to_sesame(self) -> None:
        self._assert_provider("external/sensor_clean.arff", "sesame")

    def test_munich_hourcycle_maps_to_munich(self) -> None:
        self._assert_provider("external/munich_mvgrad_2023-06_hourcycle.arff", "munich")

    def test_gecco_ffill_maps_to_gecco(self) -> None:
        self._assert_provider("external/gecco2018_ffill.arff", "gecco")

    def test_psm_maps_to_psm(self) -> None:
        self._assert_provider("external/psm.arff", "psm")

    def test_calit2_maps_to_calit2(self) -> None:
        self._assert_provider("external/calit2.arff", "calit2")

    def test_calit2_calendar_maps_to_calit2(self) -> None:
        self._assert_provider("external/calit2_calendar.arff", "calit2")

    def test_smap_folder_maps_to_telemanom(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = write_data_tree(Path(tmp))
            doc = {"form": {"targets": ["external/smap"]}}
            resolved = prep.resolve_dataset(doc, data)
            self.assertEqual(resolved["providers"], ["telemanom"])

    def test_smap_telemetry_maps_to_telemanom(self) -> None:
        self._assert_provider("external/smap/A-1_telemetry.arff", "telemanom")

    def test_msl_folder_maps_to_telemanom(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data = write_data_tree(Path(tmp))
            doc = {"form": {"targets": ["external/msl"]}}
            resolved = prep.resolve_dataset(doc, data)
            self.assertEqual(resolved["providers"], ["telemanom"])

    def test_msl_telemetry_maps_to_telemanom(self) -> None:
        self._assert_provider("external/msl/F-7_telemetry.arff", "telemanom")


if __name__ == "__main__":
    unittest.main()
