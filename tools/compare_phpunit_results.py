#!/usr/bin/env python3
"""Compares two JUnit XML logs of the same PHPUnit run, test by test:
one written under PHP, one under nphp (`phpunit --log-junit`). Either
argument may also be a folder of such logs, read together.

    python3 -I tools/compare_phpunit_results.py php_junit.xml nphp_junit.xml

Each test's result is pass, failure, error or skipped. The tool prints the
counts of each log and every test whose result differs (or that only one
log has), with the start of nphp's message, and exits with 1 when any
test differs. tools/run_phpunit_suite.sh runs PHPUnit's own test suite
under both engines and calls it; so does
tools/run_laravel_framework_suite.sh, with one log per test folder.
"""

import argparse
import pathlib
import sys
import xml.etree.ElementTree as element_tree

RESULT_NAME_ITEMS = ("pass", "failure", "error", "skipped")


def read_result_map(junit_path, root_prefix):
    """The result of every test in a JUnit log, by test name
    (`Class::method with data set #0`, or the .phpt file's path), with its
    message."""
    junit_file_items = [pathlib.Path(junit_path)]
    if junit_file_items[0].is_dir():
        junit_file_items = sorted(junit_file_items[0].glob("*.xml"))
    result_map = {}
    for test_case in read_test_case_items(junit_file_items):
        test_file = test_case.get("file", "")
        if test_file.startswith(root_prefix):
            test_file = test_file[len(root_prefix):]
        class_name = test_case.get("class")
        if class_name:
            test_name = f"{class_name}::{test_case.get('name')}"
        else:
            test_name = test_file or test_case.get("name")
        result_name, result_message = "pass", ""
        for result_element in test_case:
            if result_element.tag in ("failure", "error", "skipped"):
                result_name = result_element.tag
                result_message = (result_element.text or result_element.get("message") or "").strip()
                break
        result_map[test_name] = (result_name, result_message)
    return result_map


def read_test_case_items(junit_file_items):
    """Every <testcase> of the given logs; a log that PHPUnit didn't
    finish (its process crashed) adds nothing."""
    for junit_file in junit_file_items:
        try:
            yield from element_tree.parse(junit_file).getroot().iter("testcase")
        except element_tree.ParseError:
            print(f"{junit_file}: not a complete JUnit log", file=sys.stderr)


def count_result_items(result_map):
    count_map = dict.fromkeys(RESULT_NAME_ITEMS, 0)
    for result_name, _ in result_map.values():
        count_map[result_name] += 1
    return count_map


def format_counts(count_map):
    return ", ".join(f"{result_name} {count_map[result_name]}" for result_name in RESULT_NAME_ITEMS)


def main():
    argument_parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    argument_parser.add_argument("php_junit", help="the JUnit log written under PHP, or a folder of them")
    argument_parser.add_argument("nphp_junit", help="the JUnit log written under nphp, or a folder of them")
    argument_parser.add_argument("--root", default="", help="a path prefix to drop from test file names")
    argument_parser.add_argument("--message-lines", type=int, default=6, help="lines of each differing test's message to show")
    parsed_arguments = argument_parser.parse_args()
    root_prefix = parsed_arguments.root.rstrip("/") + "/" if parsed_arguments.root else ""
    php_result_map = read_result_map(parsed_arguments.php_junit, root_prefix)
    nphp_result_map = read_result_map(parsed_arguments.nphp_junit, root_prefix)
    print(f"php:  {len(php_result_map)} tests: {format_counts(count_result_items(php_result_map))}")
    print(f"nphp: {len(nphp_result_map)} tests: {format_counts(count_result_items(nphp_result_map))}")
    differ_count = 0
    for test_name in sorted(set(php_result_map) | set(nphp_result_map)):
        php_result, _ = php_result_map.get(test_name, ("missing", ""))
        nphp_result, nphp_message = nphp_result_map.get(test_name, ("missing", ""))
        if php_result == nphp_result:
            continue
        differ_count += 1
        print(f"\n{test_name}: php {php_result}, nphp {nphp_result}")
        for message_line in nphp_message.splitlines()[: parsed_arguments.message_lines]:
            print(f"    {message_line}")
    print(f"\n{differ_count} tests differ")
    return 1 if differ_count else 0


if __name__ == "__main__":
    sys.exit(main())
