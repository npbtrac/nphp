#!/usr/bin/env python3
"""Compare nphp's parser with PHP's on php-src `.phpt` test files.

Each `.phpt` file holds a test program in its `--FILE--` section. This tool
extracts every program, then asks both `php -l` (PHP's syntax checker) and
`nphp check` whether it is valid, and reports where they disagree.

PHP's `php -l` also reports some *compile* errors (for example "Cannot use
'abstract' as class modifier"). Those are listed separately: they are the
future compiler's job, not the parser's.

Usage:
    python3 -I tools/compare_phpt.py --php php8.5 --nphp target/release/nphp \\
        corpus/php-src/Zend/tests
"""

import argparse
import concurrent.futures
import os
import re
import shutil
import subprocess
import sys
import tempfile

SECTION = re.compile(rb"^--([A-Z_]+)--\s*$")
# Tests that need settings nphp deliberately doesn't support.
UNSUPPORTED_INI = (b"short_open_tag=1", b"short_open_tag=on", b"zend.multibyte")


def extract(path):
    """Returns the program in the test's FILE section, or None to skip."""
    with open(path, "rb") as f:
        lines = f.read().splitlines(keepends=True)
    sections, current = {}, None
    for line in lines:
        m = SECTION.match(line)
        if m:
            current = m.group(1)
            sections[current] = []
        elif current:
            sections[current].append(line)
    ini = b"".join(sections.get(b"INI", [])).lower().replace(b" ", b"")
    if any(setting in ini for setting in UNSUPPORTED_INI):
        return None
    if b"FILE" in sections:
        return b"".join(sections[b"FILE"])
    if b"FILEEOF" in sections:
        return b"".join(sections[b"FILEEOF"]).rstrip(b"\r\n")
    return None  # FILE_EXTERNAL, REDIRECTTEST, ...


def php_lint(php, path):
    out = subprocess.run([php, "-n", "-l", path], capture_output=True)
    if out.returncode == 0:
        return True, ""
    text = (out.stdout + out.stderr).decode("utf-8", "replace")
    message = next((l for l in text.splitlines() if "error" in l.lower()), text.strip())
    return False, message


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--php", default="php", help="PHP binary (default: php)")
    ap.add_argument("--nphp", default="target/release/nphp", help="nphp binary")
    ap.add_argument("--version", default=None, help="PHP version for nphp (8.4 or 8.5); default: from --php")
    ap.add_argument("--report", default=None, help="write the full list of disagreements to this file")
    ap.add_argument("tests_dir")
    args = ap.parse_args()

    version = args.version or subprocess.run(
        [args.php, "-r", "echo PHP_MAJOR_VERSION, '.', PHP_MINOR_VERSION;"], capture_output=True, text=True
    ).stdout.strip()

    workdir = tempfile.mkdtemp(prefix="nphp-phpt-")
    try:
        programs, skipped = [], 0
        for root, _, files in os.walk(args.tests_dir):
            for name in sorted(files):
                if not name.endswith(".phpt"):
                    continue
                src = os.path.join(root, name)
                code = extract(src)
                if code is None:
                    skipped += 1
                    continue
                rel = os.path.relpath(src, args.tests_dir)
                dst = os.path.join(workdir, rel[:-5] + ".php")
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                with open(dst, "wb") as f:
                    f.write(code)
                programs.append((rel, dst))

        # nphp: one run over the whole folder; files with errors are listed.
        out = subprocess.run([args.nphp, "check", "--php", version, workdir], capture_output=True)
        if out.returncode not in (0, 1):
            # A crash would silently turn every remaining file into "valid".
            print(f"error: nphp crashed (exit code {out.returncode}):", file=sys.stderr)
            print(out.stderr.decode("utf-8", "replace")[-2000:], file=sys.stderr)
            return 2
        nphp_errors = {}
        for line in out.stdout.decode("utf-8", "replace").splitlines():
            path, _, rest = line.partition(":")
            nphp_errors.setdefault(path, rest.split(": error: ", 1)[-1])

        # PHP: one `php -l` per file, in parallel.
        with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
            php_results = dict(zip((d for _, d in programs), pool.map(lambda p: php_lint(args.php, p[1]), programs)))

        agree = 0
        false_errors, missed_parse, missed_compile = [], [], []
        for rel, dst in programs:
            php_ok, php_msg = php_results[dst]
            nphp_ok = dst not in nphp_errors
            if php_ok == nphp_ok:
                agree += 1
            elif php_ok:
                false_errors.append(f"{rel}\n    nphp: {nphp_errors[dst]}")
            elif "Parse error" in php_msg:
                missed_parse.append(f"{rel}\n    php: {php_msg}")
            else:
                missed_compile.append(f"{rel}\n    php: {php_msg}")

        total = len(programs)
        print(f"PHP {version} ({args.php}): {total} test programs, {skipped} skipped")
        print(f"  agree:                                  {agree} ({100 * agree / max(total, 1):.2f}%)")
        print(f"  nphp rejects valid code (parser bug):   {len(false_errors)}")
        print(f"  nphp misses a syntax error:             {len(missed_parse)}")
        print(f"  nphp misses a compile error (expected): {len(missed_compile)}")

        report = []
        for title, items in [
            ("nphp rejects code PHP accepts", false_errors),
            ("nphp accepts code with a PHP syntax error", missed_parse),
            ("nphp accepts code PHP rejects while compiling (compiler's job)", missed_compile),
        ]:
            report.append(f"== {title}: {len(items)}")
            report.extend(items)
        if args.report:
            with open(args.report, "w") as f:
                f.write("\n".join(report) + "\n")
            print(f"  details: {args.report}")
        return 1 if false_errors or missed_parse else 0
    finally:
        shutil.rmtree(workdir, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
