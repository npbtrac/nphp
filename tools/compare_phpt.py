#!/usr/bin/env python3
"""Compare nphp with PHP on php-src `.phpt` test files.

Two modes:

**Parse** (the default): each test's program (its `--FILE--` section) is
checked by both `php -l` (PHP's syntax checker) and `nphp check`, and every
disagreement is listed. Compile errors that `php -l` also reports (such as
"Cannot use 'abstract' as class modifier") are listed separately: they are
the future compiler's job, not the parser's.

**Run** (`--run`): each test is run the way php-src's `run-tests.php` runs
it, and its output is checked against `--EXPECT--`, `--EXPECTF--` or
`--EXPECTREGEX--`. Tests are run with `nphp run` by default; `--engine php`
runs them with real PHP instead, which checks the runner itself. Results:

- PASS: the output matches;
- FAIL: it doesn't;
- UNSUPPORTED: nphp stopped with "not supported yet" (exit code 3);
- SKIP: the test can't run here (its `--SKIPIF--` says so, it needs an
  extension or a web server, ...).

A per-folder pass rate shows what to work on next. The **pass list**
(`--pass-list FILE`) is the list of tests that passed before: when any of
them doesn't pass now, the tool exits with 1, so progress never slips
backwards. `--update-pass-list` rewrites the file from this run.

`--unit-round-trip` runs every file from a compiled unit that was saved
under another path and loaded back (the save-and-load check);
`--bundle-round-trip` runs every test program from a bundle of its own,
mounted at its folder (the bundle check, #20);
`--only-pass-list` limits a run to the tests in the pass list.

**Shards** (how CI splits the run into jobs): `--shard-size N --shard-index I`
splits the tests (in name order) into as few groups of at most N tests as
it can (N is 3000 by default), all of about the same size, and runs only
the I-th (counting from 0), checking only the pass-list tests in that
group. `--list-shards` prints the shard indexes for the folders given, as a
JSON list (CI's job matrix), so new tests add shards by themselves.
`--status-file FILE` writes the result
of every test, and `--merge-status` reads such files back (in place of test
folders) and writes the per-folder pass rate of all of them together.

Usage:
    python3 -I tools/compare_phpt.py --php php8.5 corpus/php-src/Zend/tests

    python3 -I tools/compare_phpt.py --run --php php8.5 --root corpus/php-src \\
        --pass-list tests/phpt_pass_list.txt \\
        corpus/php-src/Zend/tests corpus/php-src/tests/lang
"""

import argparse
import collections
import concurrent.futures
import json
import os
import re
try:
    import resource
except ImportError:  # Windows: no per-process limits.
    resource = None
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading

SECTION_PATTERN = re.compile(rb"^--([A-Z_]+)--\s*$")
# Tests that need settings nphp deliberately doesn't support.
UNSUPPORTED_INI_ITEMS = (b"short_open_tag=1", b"short_open_tag=on", b"zend.multibyte")
# Sections for things only a web server or debugger provides.
SKIPPED_SECTION_ITEMS = (
    "REDIRECTTEST", "FILE_EXTERNAL", "EXPECT_EXTERNAL", "EXPECTF_EXTERNAL",
    "EXPECTREGEX_EXTERNAL", "POST", "POST_RAW", "PUT", "GZIP_POST", "DEFLATE_POST",
    "GET", "COOKIE", "CGI", "EXPECTHEADERS", "PHPDBG", "XFAIL", "FLAKY",
)
# php-src's run-tests.php settings for every test.
BASE_INI_ITEMS = (
    "output_handler=", "open_basedir=", "disable_functions=", "output_buffering=Off",
    "error_reporting=30719", "fatal_error_backtraces=Off", "display_errors=1",
    "display_startup_errors=1", "log_errors=0", "html_errors=0", "report_zend_debug=0",
    "docref_root=", "docref_ext=.html", "error_prepend_string=", "error_append_string=",
    "auto_prepend_file=", "auto_append_file=", "ignore_repeated_errors=0", "precision=14",
    "serialize_precision=-1", "memory_limit=128M", "zend.assertions=1",
    "zend.exception_ignore_args=0", "zend.exception_string_param_max_len=15",
    "short_open_tag=0", "date.timezone=UTC",
)
# Tests that --bundle-round-trip runs as usual, with the reason: a bundled
# file is read-only by design (#20), so a test that writes over its own
# script can't run from a bundle.
BUNDLE_ROUND_TRIP_EXCLUDED_MAP = {
    "Zend/tests/exit/exit_statements.phpt": "writes over its own script file",
}
UNSUPPORTED_EXIT_CODE = 3
TEST_TIMEOUT_SECONDS = 60
# The most memory one test program may use. Some php-src tests allocate
# until PHP stops them at its memory_limit. nphp enforces memory_limit
# too; the cap is a safety net for an engine that needs far more memory
# than PHP, or doesn't stop itself. Set
# NPHP_TEST_MEMORY_LIMIT in the repository's .env file (or the
# environment) to change it; see .env.example.
MEMORY_LIMIT_SETTING_NAME = "NPHP_TEST_MEMORY_LIMIT"
DEFAULT_MEMORY_LIMIT_TEXT = "512M"
# The .env file next to this tool's folder (the repository root).
ENV_FILE_PATH = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), ".env")
EXPECTF_REPLACEMENT_MAP = {
    b"%e": re.escape(os.sep).encode(),
    b"%s": rb"[^\r\n]+",
    b"%S": rb"[^\r\n]*",
    b"%a": rb".+?",
    b"%A": rb".*?",
    b"%w": rb"\s*",
    b"%i": rb"[+-]?\d+",
    b"%d": rb"\d+",
    b"%x": rb"[0-9a-fA-F]+",
    b"%f": rb"[+-]?(?:\d+|(?=\.\d))(?:\.\d+)?(?:[Ee][+-]?\d+)?",
    b"%c": rb".",
    b"%0": rb"\x00",
}


def read_section_map(test_path):
    """Returns the test's sections, {name: bytes}."""
    with open(test_path, "rb") as test_file:
        line_items = test_file.read().splitlines(keepends=True)
    section_map, current_name = {}, None
    for line_text in line_items:
        section_match = SECTION_PATTERN.match(line_text)
        if section_match:
            current_name = section_match.group(1).decode()
            section_map[current_name] = b""
        elif current_name:
            section_map[current_name] += line_text
    return section_map


def get_program_code(section_map):
    """Returns the program in the FILE section, or None when there is none."""
    ini_text = section_map.get("INI", b"").lower().replace(b" ", b"")
    if any(ini_setting in ini_text for ini_setting in UNSUPPORTED_INI_ITEMS):
        return None
    if "FILE" in section_map:
        return section_map["FILE"]
    if "FILEEOF" in section_map:
        return section_map["FILEEOF"].rstrip(b"\r\n")
    return None


def find_php_version(php_binary):
    return subprocess.run(
        [php_binary, "-n", "-r", "echo PHP_MAJOR_VERSION, '.', PHP_MINOR_VERSION;"],
        capture_output=True, text=True,
    ).stdout.strip()


def collect_test_path_items(test_dir_items):
    test_path_items = []
    for test_dir in test_dir_items:
        for dir_path, _, file_name_items in os.walk(test_dir):
            for file_name in sorted(file_name_items):
                if file_name.endswith(".phpt"):
                    test_path_items.append(os.path.join(dir_path, file_name))
    return sorted(test_path_items)


# ---------------------------------------------------------------------------
# Parse mode
# ---------------------------------------------------------------------------


def lint_with_php(php_binary, program_path):
    lint_output = subprocess.run([php_binary, "-n", "-l", program_path], capture_output=True)
    if lint_output.returncode == 0:
        return True, ""
    output_text = (lint_output.stdout + lint_output.stderr).decode("utf-8", "replace")
    error_line = next(
        (line_text for line_text in output_text.splitlines() if "error" in line_text.lower()),
        output_text.strip(),
    )
    return False, error_line


def compare_parsing(option_set, php_version):
    work_dir = tempfile.mkdtemp(prefix="nphp-phpt-")
    try:
        program_items, skipped_count = [], 0
        for test_path in collect_test_path_items(option_set.test_dir_items):
            program_code = get_program_code(read_section_map(test_path))
            if program_code is None:
                skipped_count += 1
                continue
            test_id = make_test_id(test_path, option_set.root_dir)
            program_path = os.path.join(work_dir, test_id[:-5] + ".php")
            os.makedirs(os.path.dirname(program_path), exist_ok=True)
            with open(program_path, "wb") as program_file:
                program_file.write(program_code)
            program_items.append((test_id, program_path))

        # nphp: one run over the whole folder; files with errors are listed.
        check_output = subprocess.run(
            [option_set.nphp_binary, "check", "--php", php_version, work_dir], capture_output=True
        )
        if check_output.returncode not in (0, 1):
            # A crash would silently turn every remaining file into "valid".
            print(f"error: nphp crashed (exit code {check_output.returncode}):", file=sys.stderr)
            print(check_output.stderr.decode("utf-8", "replace")[-2000:], file=sys.stderr)
            return 2
        nphp_error_map = {}
        for line_text in check_output.stdout.decode("utf-8", "replace").splitlines():
            program_path, _, rest_text = line_text.partition(":")
            nphp_error_map.setdefault(program_path, rest_text.split(": error: ", 1)[-1])

        # PHP: one `php -l` per file, in parallel.
        with concurrent.futures.ThreadPoolExecutor(max_workers=option_set.job_count) as thread_pool:
            php_result_items = thread_pool.map(
                lambda program_item: lint_with_php(option_set.php_binary, program_item[1]),
                program_items,
            )
            php_result_map = dict(zip((program_path for _, program_path in program_items), php_result_items))

        agree_count = 0
        false_error_items, missed_parse_items, missed_compile_items = [], [], []
        for test_id, program_path in program_items:
            php_accepts, php_message = php_result_map[program_path]
            nphp_accepts = program_path not in nphp_error_map
            if php_accepts == nphp_accepts:
                agree_count += 1
            elif php_accepts:
                false_error_items.append(f"{test_id}\n    nphp: {nphp_error_map[program_path]}")
            elif "Parse error" in php_message:
                missed_parse_items.append(f"{test_id}\n    php: {php_message}")
            else:
                missed_compile_items.append(f"{test_id}\n    php: {php_message}")

        program_count = len(program_items)
        print(f"PHP {php_version} ({option_set.php_binary}): {program_count} test programs, {skipped_count} skipped")
        print(f"  agree:                                  {agree_count} ({100 * agree_count / max(program_count, 1):.2f}%)")
        print(f"  nphp rejects valid code (parser bug):   {len(false_error_items)}")
        print(f"  nphp misses a syntax error:             {len(missed_parse_items)}")
        print(f"  nphp misses a compile error (expected): {len(missed_compile_items)}")

        if option_set.report_path:
            report_line_items = []
            for report_title, finding_items in [
                ("nphp rejects code PHP accepts", false_error_items),
                ("nphp accepts code with a PHP syntax error", missed_parse_items),
                ("nphp accepts code PHP rejects while compiling (compiler's job)", missed_compile_items),
            ]:
                report_line_items.append(f"== {report_title}: {len(finding_items)}")
                report_line_items.extend(finding_items)
            write_text_file(option_set.report_path, "\n".join(report_line_items) + "\n")
            print(f"  details: {option_set.report_path}")
        return 1 if false_error_items or missed_parse_items else 0
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)


# ---------------------------------------------------------------------------
# Run mode
# ---------------------------------------------------------------------------

TestResult = collections.namedtuple("TestResult", "test_id status_name detail_text")


def convert_expectf_to_regex(expected_text):
    """php-src's expectf_to_regex(): `%s`, `%d`, ... placeholders, and raw
    regular expressions between `%r` markers."""
    regex_part_items, start_offset = [], 0
    while start_offset < len(expected_text):
        raw_start = expected_text.find(b"%r", start_offset)
        raw_end = expected_text.find(b"%r", raw_start + 2) if raw_start != -1 else -1
        if raw_start == -1 or raw_end == -1:
            raw_start = raw_end = len(expected_text)
        regex_part_items.append(re.escape(expected_text[start_offset:raw_start]))
        if raw_end > raw_start:
            regex_part_items.append(b"(" + expected_text[raw_start + 2:raw_end] + b")")
        start_offset = raw_end + 2
    quoted_regex = b"".join(regex_part_items)
    placeholder_pattern = re.compile(b"|".join(re.escape(placeholder) for placeholder in EXPECTF_REPLACEMENT_MAP))
    return placeholder_pattern.sub(lambda placeholder_match: EXPECTF_REPLACEMENT_MAP[placeholder_match.group(0)], quoted_regex)


def check_output_match(section_map, output_bytes):
    output_text = output_bytes.strip().replace(b"\r\n", b"\n")
    if "EXPECT" in section_map:
        return output_text == section_map["EXPECT"].strip().replace(b"\r\n", b"\n")
    if "EXPECTF" in section_map:
        expected_regex = convert_expectf_to_regex(section_map["EXPECTF"].strip().replace(b"\r\n", b"\n"))
    else:
        expected_regex = section_map["EXPECTREGEX"].strip().replace(b"\r\n", b"\n")
    try:
        return re.fullmatch(expected_regex, output_text, re.DOTALL) is not None
    except re.error:
        return False  # PCRE syntax Python's re module doesn't have.


def describe_first_difference(section_map, output_bytes):
    """Where a failing test's output first leaves what PHP expects: the
    expected line and nphp's line there, so a report shows the cause even
    when it lies past the first lines of output."""
    output_text = output_bytes.strip().replace(b"\r\n", b"\n")
    if "EXPECT" in section_map:
        expected_text = section_map["EXPECT"].strip().replace(b"\r\n", b"\n")
        line_regex_items = [re.escape(expected_line) for expected_line in expected_text.split(b"\n")]
    elif "EXPECTF" in section_map:
        expected_text = section_map["EXPECTF"].strip().replace(b"\r\n", b"\n")
        line_regex_items = [convert_expectf_to_regex(expected_line) for expected_line in expected_text.split(b"\n")]
    else:
        return "the output doesn't match EXPECTREGEX"
    matched_end = 0
    for line_index in range(len(line_regex_items)):
        prefix_regex = b"\n".join(line_regex_items[: line_index + 1]) + rb"(?=\n|\Z)"
        try:
            prefix_match = re.match(prefix_regex, output_text, re.DOTALL)
        except re.error:
            return "the expected output uses regex syntax Python doesn't have"
        if prefix_match is None:
            expected_line = expected_text.split(b"\n")[line_index]
            actual_line = output_text[matched_end:].lstrip(b"\n").split(b"\n", 1)[0]
            if matched_end >= len(output_text) and line_index > 0:
                actual_line = b"(output ends here)"
            return (
                f"first difference at expected line {line_index + 1}:\n"
                f"  expected: {expected_line.decode('utf-8', 'replace')[:300]}\n"
                f"  nphp:     {actual_line.decode('utf-8', 'replace')[:300]}"
            )
        matched_end = prefix_match.end()
    return "nphp prints more than expected after the last expected line"


def build_ini_arg_items(section_map, test_dir):
    ini_arg_items = []
    for ini_setting in BASE_INI_ITEMS:
        ini_arg_items += ["-d", ini_setting]
    ini_text = section_map.get("INI", b"").decode("utf-8", "replace").replace("{PWD}", test_dir)
    # run-tests.php's mail catcher: sendmail_path={MAIL:file} writes the
    # message to the file.
    ini_text = re.sub(r"\{MAIL:(\S+)\}", lambda mail_match: f"tee {mail_match.group(1)} >/dev/null", ini_text)
    for line_text in ini_text.splitlines():
        line_text = line_text.strip()
        if line_text and not line_text.startswith(";") and "=" in line_text:
            setting_name, _, setting_value = line_text.partition("=")
            ini_arg_items += ["-d", f"{setting_name.strip()}={setting_value.strip()}"]
    return ini_arg_items


def build_env_map(section_map, test_dir, option_set, ini_arg_items):
    env_map = dict(os.environ)
    # Tests that start PHP themselves read these, as under run-tests.php:
    # the engine under test, since nphp takes php's command line.
    if option_set.engine_name == "nphp":
        php_path = option_set.nphp_binary
    else:
        php_path = shutil.which(option_set.php_binary) or option_set.php_binary
    env_map["TEST_PHP_EXECUTABLE"] = php_path
    env_map["TEST_PHP_EXECUTABLE_ESCAPED"] = shlex.quote(php_path)
    env_map["TEST_PHP_EXTRA_ARGS"] = " ".join(
        shlex.quote(ini_arg) for ini_arg in ["-n", *option_set.php_extension_arg_items, *ini_arg_items]
    )
    # ext/pdo's own tests run against a driver named here (php-src's CI
    # sets the same): SQLite in memory, unless the caller chose another.
    env_map.setdefault("PDOTEST_DSN", "sqlite::memory:")
    env_map.setdefault(
        "REDIR_TEST_DIR", os.path.join(os.path.abspath(option_set.root_dir), "ext", "pdo", "tests", "")
    )
    env_text = section_map.get("ENV", b"").decode("utf-8", "replace").replace("{PWD}", test_dir)
    for line_text in env_text.splitlines():
        if "=" in line_text:
            env_name, _, env_value = line_text.partition("=")
            env_map[env_name.strip()] = env_value.strip()
    return env_map


def read_env_file(env_file_path):
    """The `NAME=value` settings of a .env file: blank lines and `#`
    comments are skipped, and quotes around a value are removed. A missing
    file has no settings."""
    setting_map = {}
    try:
        with open(env_file_path, encoding="utf-8") as env_file:
            line_items = env_file.read().splitlines()
    except FileNotFoundError:
        return setting_map
    for line_text in line_items:
        line_text = line_text.strip()
        if not line_text or line_text.startswith("#") or "=" not in line_text:
            continue
        setting_name, _, setting_value = line_text.partition("=")
        setting_name = setting_name.strip()
        if setting_name.startswith("export "):
            setting_name = setting_name[len("export "):].strip()
        setting_value = setting_value.strip()
        if len(setting_value) >= 2 and setting_value[0] == setting_value[-1] and setting_value[0] in "\"'":
            setting_value = setting_value[1:-1]
        setting_map[setting_name] = setting_value
    return setting_map


def parse_memory_size(size_text):
    """A size written as PHP's memory_limit is: `512M`, `1G`, `65536K` or
    a number of bytes; `-1` means no limit (None). Raises ValueError for
    anything else."""
    size_match = re.fullmatch(r"\s*(-1|\d+)\s*([KMG]?)\s*", size_text, re.IGNORECASE)
    if size_match is None:
        raise ValueError(size_text)
    if size_match.group(1) == "-1":
        if size_match.group(2):
            raise ValueError(size_text)
        return None
    unit_factor = {"": 1, "K": 1024, "M": 1024 ** 2, "G": 1024 ** 3}[size_match.group(2).upper()]
    size_bytes = int(size_match.group(1)) * unit_factor
    if size_bytes == 0:
        raise ValueError(size_text)
    return size_bytes


def find_memory_limit(env_file_path):
    """The memory cap of one test program, in bytes (None: no cap): the
    environment variable wins over the .env file, which wins over the
    default."""
    limit_text = os.environ.get(MEMORY_LIMIT_SETTING_NAME)
    if limit_text is None:
        limit_text = read_env_file(env_file_path).get(MEMORY_LIMIT_SETTING_NAME, DEFAULT_MEMORY_LIMIT_TEXT)
    try:
        return parse_memory_size(limit_text)
    except ValueError:
        raise SystemExit(
            f"compare_phpt.py: {MEMORY_LIMIT_SETTING_NAME}={limit_text!r} is not a size "
            "(write it like 512M, 1G, a number of bytes, or -1 for no limit)"
        )


def make_memory_limiter(limit_bytes):
    """What to run in a test program before it starts: cap its address
    space, so past the cap its allocations fail and it stops instead of
    exhausting the machine's memory. None when there is nothing to cap."""
    if resource is None or limit_bytes is None:
        return None

    def limit_test_memory():
        resource.setrlimit(resource.RLIMIT_AS, (limit_bytes, limit_bytes))

    return limit_test_memory


def run_engine(command_items, option_set, env_map, stdin_bytes, capture_stderr):
    """Runs a test program from the php-src root, as run-tests.php does,
    with standard error merged into standard output.

    The program runs in a process group of its own, which is killed once
    the program has finished: a child it left running (the `php -S`
    server of ext/curl's tests, when the test died before stopping it)
    would otherwise keep the output pipe open forever."""
    engine_process = subprocess.Popen(
        command_items, cwd=option_set.root_dir, env=env_map,
        stdin=subprocess.PIPE if stdin_bytes is not None else None,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT if capture_stderr else subprocess.DEVNULL,
        preexec_fn=option_set.memory_limiter,
        start_new_session=True,
    )
    output_chunk_items = []

    def write_engine_input():
        try:
            engine_process.stdin.write(stdin_bytes)
            engine_process.stdin.close()
        except OSError:
            pass

    def read_engine_output():
        output_chunk_items.append(engine_process.stdout.read())

    if stdin_bytes is not None:
        threading.Thread(target=write_engine_input, daemon=True).start()
    reader_thread = threading.Thread(target=read_engine_output, daemon=True)
    reader_thread.start()
    try:
        return_code = engine_process.wait(timeout=TEST_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired:
        return_code = None
    try:
        os.killpg(engine_process.pid, signal.SIGKILL)
    except OSError:
        pass
    engine_process.wait()
    reader_thread.join()
    if return_code is None:
        return None, b""
    return return_code, b"".join(output_chunk_items)


def run_single_test(test_path, option_set, loaded_extension_set):
    test_id = make_test_id(test_path, option_set.root_dir)
    section_map = read_section_map(test_path)
    program_code = get_program_code(section_map)
    if program_code is None:
        return TestResult(test_id, "SKIP", "no runnable FILE section")
    skipped_section = next((section_name for section_name in SKIPPED_SECTION_ITEMS if section_name in section_map), None)
    if skipped_section:
        return TestResult(test_id, "SKIP", f"--{skipped_section}-- is not supported")
    if not any(section_name in section_map for section_name in ("EXPECT", "EXPECTF", "EXPECTREGEX")):
        return TestResult(test_id, "SKIP", "no EXPECT section")
    missing_extension_items = [
        extension_name
        for extension_name in section_map.get("EXTENSIONS", b"").decode().split()
        if extension_name.lower() not in loaded_extension_set
    ]
    if missing_extension_items:
        return TestResult(test_id, "SKIP", f"needs {', '.join(missing_extension_items)}")

    test_dir = os.path.dirname(os.path.abspath(test_path))
    base_path = os.path.abspath(test_path)[:-5]
    ini_arg_items = build_ini_arg_items(section_map, test_dir)
    env_map = build_env_map(section_map, test_dir, option_set, ini_arg_items)
    created_path_items = []
    # Like run-tests.php, CLEAN runs only once the test itself has run: a
    # skipped test (such as a -win32 twin on Linux) must not delete the
    # files of its twin running in parallel.
    has_program_run = False
    try:
        if "SKIPIF" in section_map:
            # nphp can't run SKIPIF code yet, so real PHP decides for both.
            skipif_path = base_path + ".skip.php"
            write_bytes_file(skipif_path, section_map["SKIPIF"])
            created_path_items.append(skipif_path)
            _, skipif_output = run_engine(
                [option_set.php_binary, "-n", *option_set.php_extension_arg_items, *ini_arg_items, skipif_path], option_set, env_map, None, True
            )
            skipif_text = skipif_output.strip().lower()
            if skipif_text.startswith((b"skip", b"xfail")):
                return TestResult(test_id, "SKIP", skipif_output.strip().decode("utf-8", "replace")[:200])

        program_path = base_path + ".php"
        write_bytes_file(program_path, program_code)
        created_path_items.append(program_path)
        script_arg_items = section_map.get("ARGS", b"").decode("utf-8", "replace").split()
        if option_set.engine_name == "php":
            command_items = [option_set.php_binary, "-n", *option_set.php_extension_arg_items, *ini_arg_items, "-f", program_path, "--", *script_arg_items]
        else:
            round_trip_items = ["--unit-round-trip"] if option_set.unit_round_trip else []
            if option_set.bundle_round_trip and test_id not in BUNDLE_ROUND_TRIP_EXCLUDED_MAP:
                round_trip_items.append("--bundle-round-trip")
            command_items = [
                option_set.nphp_binary, "run", "-n", *round_trip_items, *ini_arg_items, program_path, *script_arg_items
            ]
        capture_text = section_map.get("CAPTURE_STDIO", b"STDIN STDOUT STDERR").upper()
        has_program_run = True
        exit_code, output_bytes = run_engine(
            command_items, option_set, env_map, section_map.get("STDIN", b""), b"STDERR" in capture_text
        )
        if exit_code is None:
            return TestResult(test_id, "FAIL", f"timed out after {TEST_TIMEOUT_SECONDS}s")
        if option_set.engine_name == "nphp" and exit_code == UNSUPPORTED_EXIT_CODE:
            return TestResult(test_id, "UNSUPPORTED", output_bytes.strip().decode("utf-8", "replace")[-300:])
        if check_output_match(section_map, output_bytes):
            return TestResult(test_id, "PASS", "")
        difference_text = describe_first_difference(section_map, output_bytes)
        return TestResult(
            test_id, "FAIL", difference_text + "\n" + output_bytes.decode("utf-8", "replace")[:500]
        )
    finally:
        if has_program_run and "CLEAN" in section_map:
            clean_path = base_path + ".clean.php"
            write_bytes_file(clean_path, section_map["CLEAN"])
            created_path_items.append(clean_path)
            run_engine([option_set.php_binary, "-n", *option_set.php_extension_arg_items, *ini_arg_items, clean_path], option_set, env_map, None, True)
        for created_path in created_path_items:
            try:
                os.remove(created_path)
            except FileNotFoundError:
                pass


# Extensions nphp builds in that a distribution's PHP may ship as shared
# modules, which `php -n` doesn't load. pcntl is not in nphp, but some
# tests list it in `--EXTENSIONS--` without using it (ext/ftp/tests/007.phpt),
# and the image's PHP has it as a shared module: without loading it, PHP's
# check skips them.
SHARED_EXTENSION_ITEMS = ["ctype", "json", "hash", "filter", "random", "pcre", "mbstring", "iconv", "tokenizer", "dom", "simplexml", "xsl", "xml", "xmlwriter", "zip", "curl", "phar", "openssl", "fileinfo", "mysqlnd", "pdo", "pdo_sqlite", "pdo_mysql", "pdo_pgsql", "mysqli", "gd", "exif", "intl", "ftp", "pcntl"]


def read_module_set(php_binary, extension_arg_items):
    module_output = subprocess.run(
        [php_binary, "-n", *extension_arg_items, "-m"], capture_output=True, text=True
    ).stdout
    return {
        line_text.strip().lower()
        for line_text in module_output.splitlines()
        if line_text.strip() and not line_text.startswith("[")
    }


def find_loaded_extension_set(php_binary):
    """The extensions PHP has under -n, and the `-d extension=` arguments
    that load the shared modules it lacks (stored on the option set)."""
    loaded_extension_set = read_module_set(php_binary, [])
    extension_arg_items = []
    for extension_name in SHARED_EXTENSION_ITEMS:
        if extension_name in loaded_extension_set:
            continue
        candidate_arg_items = ["-d", f"extension={extension_name}"]
        # A module that needs another (pdo_sqlite needs pdo) loads after it.
        if extension_name in read_module_set(php_binary, extension_arg_items + candidate_arg_items):
            extension_arg_items += candidate_arg_items
            loaded_extension_set.add(extension_name)
    return loaded_extension_set, extension_arg_items


def read_pass_list(pass_list_path):
    if not os.path.exists(pass_list_path):
        return []
    with open(pass_list_path, encoding="utf-8") as pass_list_file:
        return [
            line_text.strip()
            for line_text in pass_list_file
            if line_text.strip() and not line_text.startswith("#")
        ]


def write_pass_list(pass_list_path, passed_id_items, php_version):
    header_text = (
        "# php-src tests that `nphp run` passes (see tools/compare_phpt.py --run).\n"
        "# CI fails when one of them stops passing. Regenerate with --update-pass-list.\n"
        f"# Tests are from php-src's PHP-{php_version} branch, paths relative to its root.\n"
    )
    write_text_file(pass_list_path, header_text + "".join(f"{test_id}\n" for test_id in sorted(passed_id_items)))


def build_folder_report(result_items):
    """Returns Markdown table lines: the pass rate of every test folder."""
    folder_count_map = collections.defaultdict(collections.Counter)
    for test_result in result_items:
        folder_count_map[os.path.dirname(test_result.test_id)][test_result.status_name] += 1
    folder_count_map["(all)"] = sum(folder_count_map.values(), collections.Counter())
    line_items = [
        "| Folder | Tests | Pass | Not supported yet | Fail | Skip | Pass rate |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    for folder_name in sorted(folder_count_map, key=lambda folder_key: (folder_key != "(all)", folder_key)):
        status_counter = folder_count_map[folder_name]
        run_count = status_counter["PASS"] + status_counter["FAIL"] + status_counter["UNSUPPORTED"]
        pass_rate = 100 * status_counter["PASS"] / run_count if run_count else 0.0
        line_items.append(
            f"| {folder_name} | {run_count + status_counter['SKIP']} | {status_counter['PASS']} | "
            f"{status_counter['UNSUPPORTED']} | {status_counter['FAIL']} | {status_counter['SKIP']} | {pass_rate:.1f}% |"
        )
    return line_items


def print_shard_items(option_set):
    """The shard indexes for the folders given, as a JSON list."""
    test_count = len(collect_test_path_items(option_set.test_dir_items))
    print(json.dumps(list(range(count_shard_items(test_count, option_set)))))
    return 0


def count_shard_items(test_count, option_set):
    """How many shards the tests are split into: as few as hold at most
    --shard-size tests each."""
    return max(1, -(-test_count // option_set.shard_size))


def select_shard_path_items(test_path_items, option_set):
    """The tests of the shard to run: all of them without --shard-index."""
    if option_set.shard_index is None:
        return test_path_items
    first_index, end_index = find_shard_bound_items(len(test_path_items), option_set)
    return test_path_items[first_index:end_index]


def find_shard_bound_items(test_count, option_set):
    """The first test of the shard and the one after its last: the shards
    differ in size by one test at most. A shard after the last is empty."""
    shard_count = count_shard_items(test_count, option_set)
    shard_index = min(option_set.shard_index, shard_count)
    return (shard_index * test_count // shard_count, (shard_index + 1) * test_count // shard_count)


def select_shard_listed_items(listed_id_items, all_test_id_set, shard_test_id_set, option_set):
    """The pass-list tests this run must check: those of its shard. A
    listed test that no folder has any more belongs to shard 0, so it is
    still reported once."""
    if option_set.shard_index is None:
        return listed_id_items
    return [
        test_id for test_id in listed_id_items
        if test_id in shard_test_id_set or (option_set.shard_index == 0 and test_id not in all_test_id_set)
    ]


def write_status_file(status_path, result_items):
    write_text_file(status_path, "".join(
        f"{test_result.status_name} {test_result.test_id}\n" for test_result in result_items
    ))


def merge_status_items(option_set):
    """Reads the --status-file files of every shard (the positional
    arguments) and reports the pass rate of all of them together."""
    result_items = []
    for status_path in option_set.test_dir_items:
        with open(status_path, encoding="utf-8") as status_file:
            for line_text in status_file:
                status_name, _, test_id = line_text.strip().partition(" ")
                if test_id:
                    result_items.append(TestResult(test_id, status_name, ""))
    print_result_summary(result_items, option_set, "nphp", option_set.php_version or "8.5")
    return 0


def print_result_summary(result_items, option_set, engine_label, php_version):
    status_counter = collections.Counter(test_result.status_name for test_result in result_items)
    run_count = status_counter["PASS"] + status_counter["FAIL"] + status_counter["UNSUPPORTED"]
    print(f"{len(result_items)} php-src tests run with {engine_label}, reference PHP {php_version}:")
    print(f"  pass:              {status_counter['PASS']} ({100 * status_counter['PASS'] / max(run_count, 1):.2f}% of {run_count} run)")
    print(f"  not supported yet: {status_counter['UNSUPPORTED']}")
    print(f"  fail:              {status_counter['FAIL']}")
    print(f"  skip:              {status_counter['SKIP']}")
    folder_report_items = build_folder_report(result_items)
    if option_set.show_folder_report:
        print("\n" + "\n".join(folder_report_items))
    if option_set.summary_path:
        with open(option_set.summary_path, "a", encoding="utf-8") as summary_file:
            summary_file.write(
                f"### php-src tests with {engine_label}\n\n"
                f"{status_counter['PASS']} of {run_count} pass, {status_counter['UNSUPPORTED']} use something not supported yet, "
                f"{status_counter['FAIL']} fail, {status_counter['SKIP']} skipped.\n\n"
                + "\n".join(folder_report_items) + "\n\n"
            )


def compare_running(option_set, php_version):
    loaded_extension_set, option_set.php_extension_arg_items = find_loaded_extension_set(option_set.php_binary)
    all_path_items = collect_test_path_items(option_set.test_dir_items)
    all_test_id_set = {make_test_id(test_path, option_set.root_dir) for test_path in all_path_items}
    test_path_items = select_shard_path_items(all_path_items, option_set)
    shard_test_id_set = {make_test_id(test_path, option_set.root_dir) for test_path in test_path_items}
    if option_set.shard_index is not None:
        first_index, end_index = find_shard_bound_items(len(all_path_items), option_set)
        print(f"shard {option_set.shard_index} of {count_shard_items(len(all_path_items), option_set)}: "
              f"tests {first_index + 1} to {end_index} of {len(all_path_items)}")
    if option_set.only_pass_list:
        # Only the tests that passed before: the save-and-load check runs
        # these again from saved units.
        listed_id_set = set(read_pass_list(option_set.pass_list_path))
        test_path_items = [
            test_path for test_path in test_path_items
            if make_test_id(test_path, option_set.root_dir) in listed_id_set
        ]
    with concurrent.futures.ThreadPoolExecutor(max_workers=option_set.job_count) as thread_pool:
        result_items = list(thread_pool.map(
            lambda test_path: run_single_test(test_path, option_set, loaded_extension_set), test_path_items
        ))

    engine_label = "nphp" if option_set.engine_name == "nphp" else f"php ({option_set.php_binary})"
    print_result_summary(result_items, option_set, engine_label, php_version)
    if option_set.status_path:
        write_status_file(option_set.status_path, result_items)
    if option_set.report_path:
        write_text_file(option_set.report_path, "".join(
            f"{test_result.status_name} {test_result.test_id}\n"
            + "".join(f"    {detail_line}\n" for detail_line in test_result.detail_text.splitlines()[:20])
            for test_result in result_items
            if test_result.status_name != "PASS"
        ))
        print(f"  details: {option_set.report_path}")

    exit_code = 0
    passed_id_set = {test_result.test_id for test_result in result_items if test_result.status_name == "PASS"}
    if option_set.pass_list_path:
        if option_set.update_pass_list:
            write_pass_list(option_set.pass_list_path, passed_id_set, php_version)
            print(f"  wrote {len(passed_id_set)} tests to {option_set.pass_list_path}")
        else:
            result_map = {test_result.test_id: test_result for test_result in result_items}
            listed_id_items = select_shard_listed_items(
                read_pass_list(option_set.pass_list_path), all_test_id_set, shard_test_id_set, option_set
            )
            regression_items = [test_id for test_id in listed_id_items if test_id not in passed_id_set]
            new_pass_count = len(passed_id_set - set(listed_id_items))
            if regression_items:
                exit_code = 1
                print(f"\nerror: {len(regression_items)} tests in {option_set.pass_list_path} no longer pass:")
                for test_id in regression_items:
                    regressed_result = result_map.get(test_id)
                    status_text = regressed_result.status_name if regressed_result else "NOT RUN"
                    print(f"  {status_text} {test_id}")
                    if regressed_result:
                        for detail_line in regressed_result.detail_text.splitlines()[:10]:
                            print(f"      {detail_line}")
            else:
                print(f"  every test in {option_set.pass_list_path} still passes ({len(listed_id_items)})")
            if new_pass_count:
                print(f"  {new_pass_count} more tests pass now; add them with --update-pass-list")
    return exit_code


# ---------------------------------------------------------------------------


def make_test_id(test_path, root_dir):
    return os.path.relpath(test_path, root_dir).replace(os.sep, "/")


def write_bytes_file(file_path, file_bytes):
    with open(file_path, "wb") as output_file:
        output_file.write(file_bytes)


def write_text_file(file_path, file_text):
    with open(file_path, "w", encoding="utf-8") as output_file:
        output_file.write(file_text)


def main():
    arg_parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    arg_parser.add_argument("--php", dest="php_binary", default="php", help="reference PHP binary (default: php)")
    default_nphp_path = os.path.join(os.environ.get("CARGO_TARGET_DIR") or "target", "release", "nphp")
    arg_parser.add_argument("--nphp", dest="nphp_binary", default=default_nphp_path,
                            help="nphp binary (default: release/nphp in $CARGO_TARGET_DIR, or target)")
    arg_parser.add_argument("--version", dest="php_version", default=None,
                            help="PHP version for nphp (8.5); default: from --php")
    arg_parser.add_argument("--root", dest="root_dir", default=".",
                            help="folder test names are relative to, and tests run from (the php-src checkout)")
    arg_parser.add_argument("--report", dest="report_path", default=None, help="write the details to this file")
    arg_parser.add_argument("--jobs", dest="job_count", type=int, default=os.cpu_count() or 4)
    arg_parser.add_argument("--run", dest="run_mode", action="store_true", help="run the tests and check their output")
    arg_parser.add_argument("--engine", dest="engine_name", choices=("nphp", "php"), default="nphp",
                            help="with --run: the engine to test (php checks the runner itself)")
    arg_parser.add_argument("--pass-list", dest="pass_list_path", default=None,
                            help="with --run: fail when a test in this file no longer passes")
    arg_parser.add_argument("--update-pass-list", dest="update_pass_list", action="store_true",
                            help="with --run: rewrite the pass list from this run")
    arg_parser.add_argument("--unit-round-trip", dest="unit_round_trip", action="store_true",
                            help="with --run: run every file from a saved and loaded unit (nphp run --unit-round-trip)")
    arg_parser.add_argument("--bundle-round-trip", dest="bundle_round_trip", action="store_true",
                            help="with --run: run every test program from a bundle mounted at its folder (nphp run --bundle-round-trip)")
    arg_parser.add_argument("--only-pass-list", dest="only_pass_list", action="store_true",
                            help="with --run and --pass-list: run only the tests in the pass list")
    arg_parser.add_argument("--folders", dest="show_folder_report", action="store_true",
                            help="with --run: print the pass rate of every folder")
    arg_parser.add_argument("--summary", dest="summary_path", default=None,
                            help="with --run: append a Markdown report (for $GITHUB_STEP_SUMMARY)")
    arg_parser.add_argument("--shard-size", dest="shard_size", type=int, default=3000,
                            help="with --run and --shard-index, or --list-shards: most tests per shard (default: 3000)")
    arg_parser.add_argument("--shard-index", dest="shard_index", type=int, default=None,
                            help="with --run: run only this shard (from 0)")
    arg_parser.add_argument("--list-shards", dest="shard_list_mode", action="store_true",
                            help="print the shard indexes for the folders as a JSON list, and run nothing")
    arg_parser.add_argument("--status-file", dest="status_path", default=None,
                            help="with --run: write the result of every test to this file")
    arg_parser.add_argument("--merge-status", dest="status_merge_mode", action="store_true",
                            help="read --status-file files (given instead of folders) and report them together")
    arg_parser.add_argument("test_dir_items", metavar="tests_dir", nargs="+")
    option_set = arg_parser.parse_args()
    if option_set.shard_size < 1:
        arg_parser.error("--shard-size must be 1 or more")
    if option_set.shard_index is not None and option_set.shard_index < 0:
        arg_parser.error("--shard-index must be 0 or more")
    if option_set.shard_list_mode:
        return print_shard_items(option_set)
    if option_set.status_merge_mode:
        return merge_status_items(option_set)
    if option_set.shard_index is not None and option_set.update_pass_list:
        arg_parser.error("--update-pass-list needs every test: leave out --shard-index")
    option_set.root_dir = os.path.abspath(option_set.root_dir)
    option_set.nphp_binary = os.path.abspath(option_set.nphp_binary)
    option_set.memory_limiter = make_memory_limiter(find_memory_limit(ENV_FILE_PATH))
    php_version = option_set.php_version or find_php_version(option_set.php_binary)
    if option_set.run_mode:
        return compare_running(option_set, php_version)
    return compare_parsing(option_set, php_version)


if __name__ == "__main__":
    sys.exit(main())
