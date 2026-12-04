#!/usr/bin/env python3
"""Puts every failing php-src test of a compare_phpt.py report into a named
category, so the remaining work can be read as a list of causes.

    python3 tools/categorize_phpt_failures.py target/zend_report.txt \\
        --output dev-docs/zend_test_failures.md

The report is the one `tools/compare_phpt.py --run --report ...` writes: each
failure shows where nphp's output first differs from what PHP expects. The
rules below look at that line (and at nphp's whole output) in order; the
first that matches names the category. A test no rule matches lands in
"Other differences, each with its own cause", which should stay small: add
a rule when a cause shows up there more than once.
"""

import argparse
import collections
import re

ENTRY_PATTERN = re.compile(r"^(FAIL|UNSUPPORTED) (\S+)\n((?:    .*\n?)*)", re.M)
UNDEFINED_FUNCTION_PATTERN = re.compile(r"Call to undefined (?:function|method) ([\w\\]+(?:::\w+)?)\(\)")
UNDEFINED_CLASS_PATTERN = re.compile(r'Class "([\w\\]+)" not found')
UNSUPPORTED_PATTERN = re.compile(r"not supported yet: (.+?)(?: in /\S+.*)?$", re.M)

# (category name, test) pairs, checked in order. Each test gets the
# expected line, nphp's line and nphp's whole output, all with paths left in.
CATEGORY_RULE_ITEMS = [
    (
        "Crash: nphp runs out of stack",
        lambda expected_line, nphp_line, output_text: "has overflowed its stack" in output_text,
    ),
    (
        "Crash: nphp's allocation fails (it needs more memory than PHP, past the test's address-space cap)",
        lambda expected_line, nphp_line, output_text: "memory allocation of" in output_text
        and "failed" in output_text,
    ),
    (
        "nphp needs more memory than PHP: it runs out (\"Out of memory\") where PHP finishes",
        lambda expected_line, nphp_line, output_text: "Out of memory (allocated" in nphp_line
        and "Out of memory" not in expected_line,
    ),
    (
        "Crash: nphp panics",
        lambda expected_line, nphp_line, output_text: "panicked at" in output_text,
    ),
    (
        "Runs longer than the test timeout",
        lambda expected_line, nphp_line, output_text: output_text.startswith("timed out after"),
    ),
    (
        "$GLOBALS",
        lambda expected_line, nphp_line, output_text: "$GLOBALS" in nphp_line
        or "$GLOBALS" in expected_line,
    ),
    (
        "Cycle collection and reference counts (gc_*(), debug_zval_dump(), WeakMap timing)",
        lambda expected_line, nphp_line, output_text: re.search(
            r"gc_collect_cycles|gc_status|debug_zval_dump|refcount|WeakMap|WeakReference", expected_line + nphp_line
        )
        is not None,
    ),
    (
        "Printed code (assert() messages, AST export): indentation or spacing differs",
        lambda expected_line, nphp_line, output_text: expected_line.strip() == nphp_line.strip()
        and expected_line != nphp_line,
    ),
    (
        "Property type variance: nphp rejects a valid override (\"Type of X::$p must be ...\")",
        lambda expected_line, nphp_line, output_text: re.search(r"Fatal error: Type of \S+ must be", nphp_line)
        is not None,
    ),
    (
        "Reflection's __toString() text differs",
        lambda expected_line, nphp_line, output_text: re.match(
            r"\s*(Class|Method|Function|Closure|Property|Argument|Parameter) \[", expected_line + nphp_line
        )
        is not None,
    ),
    (
        "nphp reports a fatal error PHP doesn't",
        lambda expected_line, nphp_line, output_text: nphp_line.startswith("Fatal error")
        and "Uncaught" not in nphp_line
        and not expected_line.startswith("Fatal error"),
    ),
    (
        "Destructors run at another time or in another order",
        lambda expected_line, nphp_line, output_text: re.search(r"destruct|Destructor", expected_line, re.I)
        is not None,
    ),
    (
        "Readonly and asymmetric visibility (private(set)): which error and its wording",
        lambda expected_line, nphp_line, output_text: re.search(
            r"readonly|\b(private|protected)\(set\)|reference held by property", expected_line + nphp_line
        )
        is not None,
    ),
    (
        "PHP 8.5's warning for NAN coerced to another type",
        lambda expected_line, nphp_line, output_text: "NAN value was coerced" in expected_line,
    ),
    (
        "assert() messages and AST export (zend_ast_export prints the expression)",
        lambda expected_line, nphp_line, output_text: "assert(" in expected_line + nphp_line
        or "AssertionError" in expected_line,
    ),
    (
        "Fibers: stack size settings and errors",
        lambda expected_line, nphp_line, output_text: "Fiber" in expected_line,
    ),
    (
        "Parse errors: nphp's message or position differs from PHP's",
        lambda expected_line, nphp_line, output_text: nphp_line.startswith("Parse error")
        or expected_line.startswith("Parse error"),
    ),
    (
        "Compile-time errors: nphp's message differs or nphp doesn't report it",
        lambda expected_line, nphp_line, output_text: re.match(r"Fatal error: (?!Uncaught)", expected_line)
        is not None
        and "Uncaught" not in expected_line,
    ),
    (
        "Object ids and handles (#N) differ: objects are freed or created at other times",
        lambda expected_line, nphp_line, output_text: re.sub(r"#\d+", "#N", expected_line)
        == re.sub(r"#\d+", "#N", nphp_line)
        and expected_line != nphp_line,
    ),
    (
        "Stack traces differ (frames, arguments or {main})",
        lambda expected_line, nphp_line, output_text: re.match(r"\s*#(\d+|%d) ", expected_line) is not None
        or re.match(r"\s*#\d+ ", nphp_line) is not None,
    ),
    (
        "A warning, notice or deprecation PHP gives is missing or worded differently",
        lambda expected_line, nphp_line, output_text: re.match(r"(Warning|Notice|Deprecated): ", expected_line)
        is not None,
    ),
    (
        "nphp gives a warning, notice or deprecation PHP doesn't",
        lambda expected_line, nphp_line, output_text: re.match(r"(Warning|Notice|Deprecated): ", nphp_line)
        is not None,
    ),
    (
        "An uncaught exception or error differs (class or message)",
        lambda expected_line, nphp_line, output_text: "Uncaught" in expected_line or "Uncaught" in nphp_line,
    ),
    (
        "nphp stops early (output ends before PHP's)",
        lambda expected_line, nphp_line, output_text: nphp_line == "(output ends here)",
    ),
    (
        "nphp prints more after PHP's output ends",
        lambda expected_line, nphp_line, output_text: expected_line == ""
        and nphp_line == ""
        and "more than expected" in output_text,
    ),
    (
        "A caught exception's or error's message differs",
        lambda expected_line, nphp_line, output_text: re.match(
            r"(\w*(Exception|Error)\b.*: |Cannot |Attempt to |Call to |Argument #|\w+\(\): Argument #|Unsupported operand|Undefined )",
            expected_line,
        )
        is not None,
    ),
    (
        "Recursion limits in comparisons (\"Nesting level too deep\", stack size)",
        lambda expected_line, nphp_line, output_text: re.search(
            r"Nesting level too deep|Maximum call stack size", expected_line
        )
        is not None,
    ),
    (
        "An error message the test prints itself differs",
        lambda expected_line, nphp_line, output_text: re.search(
            r"\(\): |\bmust\b|\bcannot\b|deprecated|Undefined|Unknown|released|not allowed", expected_line
        )
        is not None,
    ),
    (
        "exit() and shutdown",
        lambda expected_line, nphp_line, output_text: re.search(r"Exit|exit\(|Shutdown", expected_line + nphp_line)
        is not None,
    ),
    (
        "print_r()/var_dump() structure differs (elements or objects missing or extra)",
        lambda expected_line, nphp_line, output_text: re.match(r"\s*(\[|\)|object\(|array\()", nphp_line)
        is not None
        or re.match(r"\s*\[", expected_line) is not None,
    ),
    (
        "A value differs (var_dump/print output of a computed value)",
        lambda expected_line, nphp_line, output_text: re.match(
            r"\s*(int|float|string|bool|array|object|enum|NULL|resource)\b", expected_line + " "
        )
        is not None,
    ),
]

OTHER_CATEGORY_NAME = "Other differences, each with its own cause (read the test)"

# The last rule: a failure no rule above names is named by the feature its
# test folder covers, so it still points at the part of the engine to read.
FEATURE_FOLDER_MAP = {
    "property_hooks": "property hooks",
    "lazy_objects": "lazy objects",
    "fibers": "fibers",
    "generators": "generators",
    "try": "try, catch and finally",
    "exceptions": "exceptions and unwinding",
    "temporary_cleaning": "exceptions and unwinding",
    "weakrefs": "WeakReference and WeakMap",
    "closures": "closures",
    "first_class_callable": "closures",
    "magic_methods": "magic methods",
    "type_declarations": "type declarations and coercion",
    "type_coercion": "type declarations and coercion",
    "backtrace": "debug_backtrace()",
    "match": "match",
    "named_params": "named arguments",
    "foreach": "foreach",
    "attributes": "attributes",
    "inheritance": "inheritance",
    "constants": "constants",
    "anon": "anonymous classes",
}


def parse_report(report_text):
    """The failing and unsupported tests of a report, with their detail."""
    entry_items = []
    for entry_match in ENTRY_PATTERN.finditer(report_text):
        detail_text = "\n".join(detail_line[4:] for detail_line in entry_match.group(3).splitlines())
        entry_items.append((entry_match.group(1), entry_match.group(2), detail_text))
    return entry_items


def find_difference_lines(detail_text):
    """The expected line and nphp's line from compare_phpt.py's
    "first difference" header, or empty strings."""
    expected_match = re.search(r"^  expected: (.*)$", detail_text, re.M)
    nphp_match = re.search(r"^  nphp:     (.*)$", detail_text, re.M)
    return (
        expected_match.group(1) if expected_match else "",
        nphp_match.group(1) if nphp_match else "",
    )


def name_category(status_name, test_id, detail_text):
    """The category of one failing or unsupported test."""
    if status_name == "UNSUPPORTED":
        unsupported_match = UNSUPPORTED_PATTERN.search(detail_text)
        feature_text = unsupported_match.group(1).strip() if unsupported_match else "a feature"
        return f"Not supported yet: {feature_text}"
    expected_line, nphp_line = find_difference_lines(detail_text)
    function_match = UNDEFINED_FUNCTION_PATTERN.search(nphp_line)
    if function_match and function_match.group(1) not in expected_line:
        return f"Missing built-in: {function_match.group(1)}()"
    class_match = UNDEFINED_CLASS_PATTERN.search(nphp_line)
    if class_match and class_match.group(1) not in expected_line:
        return f"Missing built-in class: {class_match.group(1)}"
    for category_name, category_test in CATEGORY_RULE_ITEMS:
        if category_test(expected_line, nphp_line, detail_text):
            return category_name
    path_part_items = test_id.split("/")
    feature_name = next(
        (FEATURE_FOLDER_MAP[path_part] for path_part in path_part_items[:-1] if path_part in FEATURE_FOLDER_MAP), None
    )
    if feature_name:
        return f"Other behaviour of {feature_name} differs"
    return OTHER_CATEGORY_NAME


def group_category_items(entry_items):
    """Categories with their tests, most tests first; the small "missing
    built-in" and "not supported yet" categories are grouped under one
    heading each."""
    category_map = collections.defaultdict(list)
    for status_name, test_id, detail_text in entry_items:
        category_map[name_category(status_name, test_id, detail_text)].append(test_id)
    return sorted(category_map.items(), key=lambda category_entry: (-len(category_entry[1]), category_entry[0]))


def write_markdown(category_items, total_count, title_text):
    """The categories as a Markdown page: a table of counts, then each
    category's tests."""
    group_prefix_items = ("Missing built-in: ", "Missing built-in class: ", "Not supported yet: ")
    line_items = [
        f"# {title_text}",
        "",
        "Generated by `tools/categorize_phpt_failures.py` from a `tools/compare_phpt.py --run` report; "
        "regenerate it rather than editing it.",
        "",
        f"{total_count} tests fail or stop with \"not supported yet\".",
        "",
        "| Category | Tests |",
        "| --- | ---: |",
    ]
    grouped_count_map = collections.Counter()
    for category_name, test_id_items in category_items:
        group_prefix = next((prefix for prefix in group_prefix_items if category_name.startswith(prefix)), None)
        if group_prefix:
            grouped_count_map[group_prefix.rstrip(": ")] += len(test_id_items)
    shown_group_set = set()
    for category_name, test_id_items in category_items:
        group_prefix = next((prefix for prefix in group_prefix_items if category_name.startswith(prefix)), None)
        if group_prefix:
            group_name = group_prefix.rstrip(": ")
            if group_name not in shown_group_set:
                shown_group_set.add(group_name)
                line_items.append(f"| {group_name} (each listed below) | {grouped_count_map[group_name]} |")
            continue
        line_items.append(f"| {category_name} | {len(test_id_items)} |")
    for category_name, test_id_items in category_items:
        line_items += ["", f"## {category_name} ({len(test_id_items)})", ""]
        line_items += [f"- `{test_id}`" for test_id in sorted(test_id_items)]
    return "\n".join(line_items) + "\n"


def main():
    arg_parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    arg_parser.add_argument("report_path", help="a report written by compare_phpt.py --run --report")
    arg_parser.add_argument("--output", dest="output_path", default=None, help="write Markdown here")
    arg_parser.add_argument("--prefix", dest="test_prefix", default="", help="only tests whose id starts with this")
    arg_parser.add_argument("--title", dest="title_text", default="php-src test failures by cause")
    option_set = arg_parser.parse_args()
    with open(option_set.report_path, encoding="utf-8", errors="replace") as report_file:
        entry_items = [
            entry_item
            for entry_item in parse_report(report_file.read())
            if entry_item[1].startswith(option_set.test_prefix)
        ]
    category_items = group_category_items(entry_items)
    markdown_text = write_markdown(category_items, len(entry_items), option_set.title_text)
    if option_set.output_path:
        with open(option_set.output_path, "w", encoding="utf-8") as output_file:
            output_file.write(markdown_text)
    for category_name, test_id_items in category_items:
        print(f"{len(test_id_items):5}  {category_name}")
    print(f"{len(entry_items):5}  total")


if __name__ == "__main__":
    main()
