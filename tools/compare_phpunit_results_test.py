#!/usr/bin/env python3
"""Tests of compare_phpunit_results.py: a JUnit log or a folder of them
(tools/run_laravel_framework_suite.sh writes one per test folder) is read
test by test, a log that PHPUnit didn't finish adds nothing, and the
exit status says whether any test's result differs.

    python3 -I tools/compare_phpunit_results_test.py
"""

import contextlib
import importlib.util
import io
import os
import sys
import tempfile
import unittest

TOOL_DIR = os.path.dirname(os.path.abspath(__file__))
COMPARE_SPEC = importlib.util.spec_from_file_location(
    "compare_phpunit_results", os.path.join(TOOL_DIR, "compare_phpunit_results.py")
)
compare_phpunit_results = importlib.util.module_from_spec(COMPARE_SPEC)
COMPARE_SPEC.loader.exec_module(compare_phpunit_results)

PASSING_LOG = '<testsuites><testsuite><testcase class="A\\FirstTest" name="test_one" file="/root/tests/A/FirstTest.php"/></testsuite></testsuites>'
FAILING_LOG = '<testsuites><testsuite><testcase class="A\\FirstTest" name="test_one"><failure>expected 1</failure></testcase></testsuite></testsuites>'
SECOND_LOG = '<testsuites><testsuite><testcase class="B\\SecondTest" name="test_two"><skipped/></testcase></testsuite></testsuites>'
CRASHED_LOG = '<testsuites><testsuite><testcase class="C\\ThirdTest" name="test_three"/>'


def write_file(folder_path, file_name, file_text):
    file_path = os.path.join(folder_path, file_name)
    with open(file_path, "w", encoding="utf-8") as output_file:
        output_file.write(file_text)
    return file_path


def run_compare(*argument_items):
    """compare_phpunit_results's exit status and what it printed."""
    output_buffer = io.StringIO()
    saved_argument_items = sys.argv
    sys.argv = ["compare_phpunit_results.py", *argument_items]
    try:
        with contextlib.redirect_stdout(output_buffer), contextlib.redirect_stderr(io.StringIO()):
            exit_status = compare_phpunit_results.main()
    finally:
        sys.argv = saved_argument_items
    return exit_status, output_buffer.getvalue()


class ReadResultMapTest(unittest.TestCase):
    def test_folder_logs_are_read_together(self):
        with tempfile.TemporaryDirectory() as folder_path:
            write_file(folder_path, "A.xml", PASSING_LOG)
            write_file(folder_path, "B.xml", SECOND_LOG)
            result_map = compare_phpunit_results.read_result_map(folder_path, "")
        self.assertEqual(result_map["A\\FirstTest::test_one"][0], "pass")
        self.assertEqual(result_map["B\\SecondTest::test_two"][0], "skipped")
        self.assertEqual(len(result_map), 2)

    def test_unfinished_log_adds_nothing(self):
        with tempfile.TemporaryDirectory() as folder_path:
            write_file(folder_path, "A.xml", PASSING_LOG)
            write_file(folder_path, "C.xml", CRASHED_LOG)
            with contextlib.redirect_stderr(io.StringIO()) as error_buffer:
                result_map = compare_phpunit_results.read_result_map(folder_path, "")
        self.assertEqual(list(result_map), ["A\\FirstTest::test_one"])
        self.assertIn("not a complete JUnit log", error_buffer.getvalue())

    def test_single_log_file_still_works(self):
        with tempfile.TemporaryDirectory() as folder_path:
            log_path = write_file(folder_path, "php_junit.xml", FAILING_LOG)
            result_map = compare_phpunit_results.read_result_map(log_path, "")
        self.assertEqual(result_map["A\\FirstTest::test_one"], ("failure", "expected 1"))


class MainTest(unittest.TestCase):
    def test_same_results_exit_with_zero(self):
        with tempfile.TemporaryDirectory() as php_folder, tempfile.TemporaryDirectory() as nphp_folder:
            write_file(php_folder, "A.xml", PASSING_LOG)
            write_file(nphp_folder, "A.xml", PASSING_LOG)
            exit_status, output_text = run_compare(php_folder, nphp_folder)
        self.assertEqual(exit_status, 0)
        self.assertIn("0 tests differ", output_text)

    def test_different_results_exit_with_one(self):
        with tempfile.TemporaryDirectory() as php_folder, tempfile.TemporaryDirectory() as nphp_folder:
            write_file(php_folder, "A.xml", PASSING_LOG)
            write_file(php_folder, "B.xml", SECOND_LOG)
            write_file(nphp_folder, "A.xml", FAILING_LOG)
            exit_status, output_text = run_compare(php_folder, nphp_folder)
        self.assertEqual(exit_status, 1)
        self.assertIn("A\\FirstTest::test_one: php pass, nphp failure", output_text)
        self.assertIn("B\\SecondTest::test_two: php skipped, nphp missing", output_text)
        self.assertIn("2 tests differ", output_text)


if __name__ == "__main__":
    unittest.main()
