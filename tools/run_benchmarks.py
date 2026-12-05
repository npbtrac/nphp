#!/usr/bin/env python3
"""Times the micro-benchmarks in tools/benchmarks/ with nphp and PHP.

Each script runs several times with each engine; the table shows the
median CPU time (user + system, so a loaded machine changes it less than
wall time) and checks that both engines printed the same output.

    python3 -I tools/run_benchmarks.py --nphp target/release/nphp [--php php] [--rounds 5] [name ...]
"""

import argparse
import os
import resource
import statistics
import subprocess
import sys

BENCHMARK_FOLDER = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'benchmarks')


def measure_run(command_items):
    """Runs a command; returns its CPU seconds and its output."""
    usage_before = resource.getrusage(resource.RUSAGE_CHILDREN)
    completed_process = subprocess.run(command_items, capture_output=True, check=False)
    usage_after = resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu_seconds = (usage_after.ru_utime - usage_before.ru_utime) + (
        usage_after.ru_stime - usage_before.ru_stime)
    return cpu_seconds, completed_process.stdout


def time_engine(engine_command, script_path, round_count):
    """The median CPU seconds of `round_count` runs, and the output."""
    cpu_items = []
    output_bytes = b''
    for _ in range(round_count):
        cpu_seconds, output_bytes = measure_run(engine_command + [script_path])
        cpu_items.append(cpu_seconds)
    return statistics.median(cpu_items), output_bytes


def main():
    argument_parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    argument_parser.add_argument('--nphp', required=True, help='the nphp binary')
    argument_parser.add_argument('--php', default='php', help='the php binary (run with -n)')
    argument_parser.add_argument('--rounds', type=int, default=5, help='runs per engine')
    argument_parser.add_argument('name_items', nargs='*', help='benchmarks to run (default: all)')
    parsed_arguments = argument_parser.parse_args()
    script_names = sorted(
        file_name[:-4] for file_name in os.listdir(BENCHMARK_FOLDER) if file_name.endswith('.php'))
    if parsed_arguments.name_items:
        script_names = [name for name in script_names if name in parsed_arguments.name_items]
    has_mismatch = False
    print('%-24s %10s %10s %7s' % ('benchmark', 'nphp (s)', 'php (s)', 'ratio'))
    for script_name in script_names:
        script_path = os.path.join(BENCHMARK_FOLDER, script_name + '.php')
        nphp_seconds, nphp_output = time_engine(
            [parsed_arguments.nphp, '-n'], script_path, parsed_arguments.rounds)
        php_seconds, php_output = time_engine(
            [parsed_arguments.php, '-n'], script_path, parsed_arguments.rounds)
        ratio_text = '%.1fx' % (nphp_seconds / php_seconds) if php_seconds > 0 else '-'
        mismatch_note = '' if nphp_output == php_output else '  (output differs)'
        has_mismatch = has_mismatch or bool(mismatch_note)
        print('%-24s %10.3f %10.3f %7s%s' % (
            script_name, nphp_seconds, php_seconds, ratio_text, mismatch_note))
    return 1 if has_mismatch else 0


if __name__ == '__main__':
    sys.exit(main())
