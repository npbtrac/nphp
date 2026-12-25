#!/usr/bin/env python3
"""Each part of an epic's script alone, against PHP (dev-docs/08-benchmarks.md).

PHP, nphp's interpreter mode and the compiled program run in turn, ROUNDS
times (10 when not set), and the middle time and the middle peak memory
of each are printed. Each round runs each command twice: once timed, and
once for its peak memory, the process's own VmHWM, read when it is about
to exit (ptrace's exit event stops it there), as php_comparison_test
reads it. A parent's wait4 would count the memory of the forked process
before it became the program, and a traced process stops at each signal
it gets, which takes time.

    python3 comparison/compare_parts.py [part.php ...]

With no part named, every part of every comparison/parts-epic-N/ folder.
The parts of large arrays (comparison/parts-epic-N-large/) are measured
only when they are named: they are measured by hand, and take longer.

NPHP_BINARY names nphp (target/release/nphp when not set) and
PHP_BINARY names PHP (php when not set). Linux on x86-64 only.
"""

import ctypes
import os
import signal
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

PTRACE_TRACEME = 0
PTRACE_CONT = 7
PTRACE_SETOPTIONS = 0x4200
PTRACE_O_TRACEEXIT = 0x40
PTRACE_EVENT_EXIT = 6

COMPARISON_FOLDER = Path(__file__).resolve().parent
REPOSITORY_FOLDER = COMPARISON_FOLDER.parent

system_library = ctypes.CDLL(None, use_errno=True)
system_library.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]


def measure_time(command_items):
    """The time (ms) of one run of a command."""
    with open(os.devnull, "wb") as null_output:
        start_time = time.perf_counter()
        subprocess.run(command_items, stdout=null_output, stderr=null_output, check=False)
        return (time.perf_counter() - start_time) * 1000


def measure_memory(command_items):
    """The peak memory (KiB) of one run of a command."""
    null_output = os.open(os.devnull, os.O_WRONLY)
    traced_process = subprocess.Popen(
        command_items,
        stdout=null_output,
        stderr=null_output,
        preexec_fn=lambda: system_library.ptrace(PTRACE_TRACEME, 0, None, None),
    )
    os.close(null_output)
    # Stopped where it starts the program: from then on, its exit stops it.
    os.waitpid(traced_process.pid, 0)
    system_library.ptrace(
        PTRACE_SETOPTIONS, traced_process.pid, None, ctypes.c_void_p(PTRACE_O_TRACEEXIT)
    )
    system_library.ptrace(PTRACE_CONT, traced_process.pid, None, None)
    peak_memory = 0
    while True:
        _, wait_status = os.waitpid(traced_process.pid, 0)
        if os.WIFEXITED(wait_status) or os.WIFSIGNALED(wait_status):
            break
        passed_signal = os.WSTOPSIG(wait_status)
        if wait_status >> 8 == signal.SIGTRAP | PTRACE_EVENT_EXIT << 8:
            peak_memory = read_peak_memory(traced_process.pid)
            passed_signal = 0
        system_library.ptrace(
            PTRACE_CONT, traced_process.pid, None, ctypes.c_void_p(passed_signal)
        )
    return peak_memory


def read_peak_memory(process_id):
    """A process's VmHWM, in KiB."""
    with open(f"/proc/{process_id}/status", encoding="ascii") as status_file:
        for status_line in status_file:
            if status_line.startswith("VmHWM:"):
                return int(status_line.split()[1])
    return 0


def compare_part(part_path, nphp_binary, php_binary, round_count, work_folder):
    """Prints a part's middle times and memory, and nphp's shares of PHP's."""
    program_path = Path(work_folder) / (part_path.stem + ".bin")
    subprocess.run(
        [nphp_binary, "compile", "-n", str(part_path), "-o", str(program_path)], check=True
    )
    command_map = {
        "PHP": [php_binary, "-n", str(part_path)],
        "interpreter": [nphp_binary, str(part_path)],
        "compiled": [str(program_path)],
    }
    time_map = {mode_name: [] for mode_name in command_map}
    memory_map = {mode_name: [] for mode_name in command_map}
    for _ in range(round_count):
        for mode_name, command_items in command_map.items():
            time_map[mode_name].append(measure_time(command_items))
            memory_map[mode_name].append(measure_memory(command_items))
    middle_times = {mode_name: statistics.median(time_items) for mode_name, time_items in time_map.items()}
    middle_memory = {mode_name: statistics.median(memory_items) for mode_name, memory_items in memory_map.items()}
    report_parts = [f"{part_path.parent.name}/{part_path.name}"]
    for mode_name in command_map:
        share_text = ""
        if mode_name != "PHP":
            share_text = (
                f" ({100 * middle_times[mode_name] / middle_times['PHP']:.1f}%,"
                f" {100 * middle_memory[mode_name] / middle_memory['PHP']:.1f}%)"
            )
        report_parts.append(
            f"{mode_name} {middle_times[mode_name]:.1f} ms {middle_memory[mode_name]:.0f} KiB{share_text}"
        )
    print(" | ".join(report_parts), flush=True)


def run_comparison():
    """Compares the parts named, or every part of the folder."""
    nphp_binary = os.environ.get("NPHP_BINARY", str(REPOSITORY_FOLDER / "target/release/nphp"))
    php_binary = os.environ.get("PHP_BINARY", "php")
    round_count = int(os.environ.get("ROUNDS", "10"))
    part_paths = [Path(part_name).resolve() for part_name in sys.argv[1:]] or sorted(
        part_path
        for part_path in COMPARISON_FOLDER.glob("parts-epic-*/*.php")
        if not part_path.parent.name.endswith("-large")
    )
    with tempfile.TemporaryDirectory() as work_folder:
        for part_path in part_paths:
            compare_part(part_path, nphp_binary, php_binary, round_count, work_folder)


if __name__ == "__main__":
    run_comparison()
