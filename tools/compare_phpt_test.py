#!/usr/bin/env python3
"""Tests of compare_phpt.py's shards (--shard-index, --list-shards,
--merge-status): every test runs in exactly one shard, every pass-list
test is checked by exactly one shard, and the merged report counts every
test once.

    python3 -I tools/compare_phpt_test.py
"""

import argparse
import contextlib
import importlib.util
import io
import os
import tempfile
import unittest

TOOL_DIR = os.path.dirname(os.path.abspath(__file__))
COMPARE_SPEC = importlib.util.spec_from_file_location("compare_phpt", os.path.join(TOOL_DIR, "compare_phpt.py"))
compare_phpt = importlib.util.module_from_spec(COMPARE_SPEC)
COMPARE_SPEC.loader.exec_module(compare_phpt)


class ShardSelectionTest(unittest.TestCase):
    def test_every_test_runs_in_exactly_one_shard(self):
        test_path_items = [f"t/{test_number:04}.phpt" for test_number in range(905)]
        shard_count = -(-len(test_path_items) // 300)
        seen_path_items = []
        for shard_index in range(shard_count):
            option_set = make_option_set(shard_index=shard_index)
            shard_path_items = compare_phpt.select_shard_path_items(test_path_items, option_set)
            self.assertLessEqual(len(shard_path_items), 300)
            seen_path_items += shard_path_items
        self.assertEqual(seen_path_items, test_path_items)
        self.assertEqual(compare_phpt.select_shard_path_items(test_path_items, make_option_set(shard_index=4)), [])

    def test_no_shard_index_runs_every_test(self):
        test_path_items = ["a.phpt", "b.phpt"]
        self.assertEqual(compare_phpt.select_shard_path_items(test_path_items, make_option_set()), test_path_items)

    def test_every_listed_test_is_checked_by_exactly_one_shard(self):
        all_test_id_set = {"t/a.phpt", "t/b.phpt", "t/c.phpt"}
        listed_id_items = ["t/a.phpt", "t/c.phpt", "t/gone.phpt"]
        shard_id_set_items = [{"t/a.phpt", "t/b.phpt"}, {"t/c.phpt"}]
        checked_id_items = []
        for shard_index, shard_test_id_set in enumerate(shard_id_set_items):
            checked_id_items += compare_phpt.select_shard_listed_items(
                listed_id_items, all_test_id_set, shard_test_id_set, make_option_set(shard_index=shard_index)
            )
        # A listed test that no folder has any more is reported by shard 0.
        self.assertEqual(sorted(checked_id_items), sorted(listed_id_items))


class ShardListTest(unittest.TestCase):
    def test_shard_count_follows_the_test_count(self):
        with tempfile.TemporaryDirectory() as test_dir:
            for test_number in range(601):
                with open(os.path.join(test_dir, f"{test_number:04}.phpt"), "w", encoding="utf-8") as test_file:
                    test_file.write("--FILE--\n<?php\n")
            option_set = make_option_set(test_dir_items=[test_dir])
            printed_output = io.StringIO()
            with contextlib.redirect_stdout(printed_output):
                compare_phpt.print_shard_items(option_set)
            self.assertEqual(printed_output.getvalue().strip(), "[0, 1, 2]")


class StatusMergeTest(unittest.TestCase):
    def test_merged_report_counts_every_shard(self):
        with tempfile.TemporaryDirectory() as work_dir:
            status_path_items = []
            for shard_index, result_items in enumerate([
                [compare_phpt.TestResult("Zend/tests/a.phpt", "PASS", "")],
                [compare_phpt.TestResult("Zend/tests/b.phpt", "FAIL", "out"),
                 compare_phpt.TestResult("ext/json/tests/c.phpt", "SKIP", "")],
            ]):
                status_path = os.path.join(work_dir, f"phpt-status-{shard_index}.txt")
                compare_phpt.write_status_file(status_path, result_items)
                status_path_items.append(status_path)
            summary_path = os.path.join(work_dir, "summary.md")
            option_set = make_option_set(test_dir_items=status_path_items, summary_path=summary_path)
            with contextlib.redirect_stdout(io.StringIO()):
                compare_phpt.merge_status_items(option_set)
            with open(summary_path, encoding="utf-8") as summary_file:
                summary_text = summary_file.read()
            self.assertIn("1 of 2 pass, 0 use something not supported yet, 1 fail, 1 skipped.", summary_text)
            self.assertIn("| Zend/tests | 2 | 1 | 0 | 1 | 0 | 50.0% |", summary_text)
            self.assertIn("| ext/json/tests | 1 | 0 | 0 | 0 | 1 | 0.0% |", summary_text)


def make_option_set(shard_index=None, test_dir_items=(), summary_path=None):
    return argparse.Namespace(
        shard_size=300,
        shard_index=shard_index,
        test_dir_items=list(test_dir_items),
        summary_path=summary_path,
        show_folder_report=False,
        php_version="8.5",
    )


if __name__ == "__main__":
    unittest.main()
