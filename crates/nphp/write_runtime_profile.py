#!/usr/bin/env python3
"""Writes crates/nphp/runtime_profile.profdata: how often each branch of the
runtime of compiled programs is taken while the comparison scripts run; and
hot_runtime_functions.txt: the functions the loops of the whole scripts run,
then those that only a part's loop runs.

Every build reads them (build.rs) to lay the paths taken most out together;
the runtime's code does the same with or without them. Run this script after
a change to the runtime a measured loop spends its time in, and commit the
files: a function changed since is built with no profile.

The runtime has no memory of its own for the counts. So a build made with
NPHP_COUNTS_RUNTIME=1 leaves the place for them empty, and this script
gives each compiled program one more piece of memory there, stops the
program when it is about to exit, and reads the counts.

It needs llvm-profdata of the Rust the project is built with:
  rustup component add llvm-tools
"""

import ctypes
import hashlib
import os
import pathlib
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import zlib

# As in build.rs, PROFILED_PIECES.
PIECE_NAMES = [
    "native_runtime",
    "names_runtime",
    "numbers_runtime",
    "arrays_runtime",
    "types_runtime",
    "texts_runtime",
]
# How often a script whose loop runs a function has run it, at least: the
# loops have 1,000,000 turns.
LEAST_HOT_COUNT = 400_000
MIXED_SCRIPT = "script-overall.php"
PARTS_NAME = "the parts alone"
# The piece whose list has what only a part's loop runs too, as no whole
# script's loop runs it: the compiler shares no instructions of a listed
# function. In the pieces every program with names carries it would cost up
# to 9 KiB each, and no part is faster for it.
PARTS_PIECES = ("types_runtime",)
COUNTS_ADDRESS = 0x6000_0000
COUNTS_SIZE = 0x100_0000 * len(PIECE_NAMES)
# One record of __llvm_prf_data, as LLVM 23 writes it: the name's hash, the
# function's, where its counts are (from the record), four addresses not
# used here, how many counts, and how many values and bytes it has of
# other kinds.
RECORD_FORMAT = "<QQq4QI3HxxI"
RECORD_SIZE = struct.calcsize(RECORD_FORMAT)

PTRACE_TRACEME = 0
PTRACE_CONT = 7
PTRACE_SETOPTIONS = 0x4200
PTRACE_O_TRACEEXIT = 0x40
PTRACE_EVENT_EXIT = 6

c_library = ctypes.CDLL(None, use_errno=True)
c_library.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]
c_library.ptrace.restype = ctypes.c_long


def add_count_memory(program_path):
    """Gives a compiled program zeroed memory for the counts: its program
    headers are written again at the end of the file, with one more."""
    program_bytes = bytearray(program_path.read_bytes())
    header_offset = struct.unpack_from("<Q", program_bytes, 32)[0]
    header_size, header_count = struct.unpack_from("<HH", program_bytes, 54)
    header_bytes = program_bytes[header_offset : header_offset + header_size * header_count]
    header_bytes += struct.pack(
        "<IIQQQQQQ", 1, 6, 0, COUNTS_ADDRESS, COUNTS_ADDRESS, 0, COUNTS_SIZE, 4096
    )
    program_bytes += bytes(-len(program_bytes) % 16)
    struct.pack_into("<Q", program_bytes, 32, len(program_bytes))
    struct.pack_into("<H", program_bytes, 56, header_count + 1)
    program_path.write_bytes(program_bytes + header_bytes)


def read_run_counts(program_path, working_folder):
    """Runs a program to its end, and gives the memory of its counts."""
    process_id = os.fork()
    if process_id == 0:
        os.chdir(working_folder)
        empty_file = os.open(os.devnull, os.O_RDWR)
        for file_number in range(3):
            os.dup2(empty_file, file_number)
        c_library.ptrace(PTRACE_TRACEME, 0, None, None)
        os.execv(program_path, [str(program_path)])
    os.waitpid(process_id, 0)
    c_library.ptrace(PTRACE_SETOPTIONS, process_id, None, PTRACE_O_TRACEEXIT)
    count_bytes = b""
    resume_signal = 0
    while True:
        c_library.ptrace(PTRACE_CONT, process_id, None, resume_signal)
        _, wait_status = os.waitpid(process_id, 0)
        if not os.WIFSTOPPED(wait_status):
            return count_bytes
        resume_signal = os.WSTOPSIG(wait_status)
        if wait_status >> 16 == PTRACE_EVENT_EXIT:
            with open(f"/proc/{process_id}/mem", "rb", buffering=0) as memory_file:
                memory_file.seek(COUNTS_ADDRESS)
                count_bytes = memory_file.read(COUNTS_SIZE)
        if resume_signal == signal.SIGTRAP:
            resume_signal = 0


def read_section(piece_path, section_name, output_folder):
    """The bytes of a section of a piece, and its address."""
    section_path = output_folder / "section.bin"
    subprocess.run(
        ["objcopy", "-O", "binary", f"--only-section={section_name}", piece_path, section_path],
        check=True,
    )
    header_text = subprocess.run(
        ["readelf", "-SW", piece_path], check=True, capture_output=True, text=True
    ).stdout
    for header_line in header_text.splitlines():
        header_words = header_line.partition("]")[2].split()
        if header_words[:1] == [section_name]:
            return section_path.read_bytes(), int(header_words[2], 16)
    raise SystemExit(f"{piece_path} has no {section_name}: built with NPHP_COUNTS_RUNTIME=1?")


def read_function_names(name_bytes):
    """The functions' names by their hashes: groups of them, each with its
    length, its length when packed (0 when it isn't), and its names."""
    names_by_hash = {}
    byte_place = 0

    def read_length():
        nonlocal byte_place
        length_value = shift_count = 0
        while True:
            length_byte = name_bytes[byte_place]
            byte_place += 1
            length_value |= (length_byte & 0x7F) << shift_count
            shift_count += 7
            if length_byte < 0x80:
                return length_value

    while byte_place < len(name_bytes):
        if name_bytes[byte_place] == 0:
            byte_place += 1
            continue
        plain_length = read_length()
        packed_length = read_length()
        group_bytes = name_bytes[byte_place : byte_place + (packed_length or plain_length)]
        byte_place += len(group_bytes)
        if packed_length:
            group_bytes = zlib.decompress(group_bytes)
        for function_name in group_bytes.split(b"\x01"):
            name_hash = int.from_bytes(hashlib.md5(function_name).digest()[:8], "little")
            names_by_hash[name_hash] = function_name.decode()
    return names_by_hash


def write_run_profile(count_bytes, piece_items, profile_path):
    """Writes one run's counts as a profile in LLVM's text form, and gives
    the symbols of the functions its loop ran, for each piece."""
    profile_lines = [":ir"]
    hot_groups = []
    for record_bytes, records_address, names_by_hash in piece_items:
        hot_names = []
        hot_groups.append(hot_names)
        if len(record_bytes) % RECORD_SIZE != 0:
            raise SystemExit("this Rust's LLVM writes its records in another way")
        for record_offset in range(0, len(record_bytes), RECORD_SIZE):
            record_values = struct.unpack_from(RECORD_FORMAT, record_bytes, record_offset)
            name_hash, function_hash, counts_distance = record_values[:3]
            count_total = record_values[7]
            counts_offset = (
                records_address + record_offset + counts_distance - COUNTS_ADDRESS
            ) & 0xFFFF_FFFF_FFFF_FFFF
            branch_counts = struct.unpack_from(f"<{count_total}Q", count_bytes, counts_offset)
            if any(branch_counts):
                function_name = names_by_hash[name_hash]
                if max(branch_counts) >= LEAST_HOT_COUNT:
                    # One that is not exported has its file's name before.
                    hot_names.append(function_name.rpartition(";")[2])
                profile_lines += [
                    function_name,
                    str(function_hash),
                    str(count_total),
                    *map(str, branch_counts),
                    "",
                ]
    profile_path.write_text("\n".join(profile_lines) + "\n")
    return hot_groups


def write_hot_list(script_groups, list_path):
    """Writes the functions the scripts' loops ran, piece by piece and script
    by script, each function once: first those of the script that runs the
    most of the piece, whose loop has the least room in what the processor
    keeps decoded; then those of MIXED_SCRIPT, which has some of all the
    others; last those that only the loops of the parts run."""
    list_lines = [
        "# The functions of the runtime's pieces that the loops of the whole scripts",
        "# run, those of one script together: build.rs has the linker put them first in",
        "# each piece, so that they are spread evenly over the places the processor has",
        "# for decoded code; then those that only a part's loop runs. Written by",
        "# write_runtime_profile.py.",
    ]
    for piece_index, piece_name in enumerate(PIECE_NAMES):
        for script_name, hot_groups in sorted(
            script_groups,
            key=lambda group: (
                group[0] == PARTS_NAME,
                group[0] == MIXED_SCRIPT,
                -len(group[1][piece_index]),
                group[0],
            ),
        ):
            new_names = sorted(set(hot_groups[piece_index]) - set(list_lines))
            if new_names:
                list_lines += [f"# {piece_name}: {script_name}", *new_names]
    list_path.write_text("\n".join(list_lines) + "\n")


def write_profile(nphp_path, piece_folder, comparison_folder, crate_folder):
    """Compiles and runs each script, and merges the counts of all runs."""
    compiler_root = subprocess.run(
        ["rustc", "--print", "sysroot"],
        check=True,
        cwd=pathlib.Path(__file__).resolve().parent,
        capture_output=True,
        text=True,
    ).stdout.strip()
    profile_tool = next(pathlib.Path(compiler_root).glob("lib/rustlib/*/bin/llvm-profdata"), None)
    if profile_tool is None:
        raise SystemExit("llvm-profdata is missing: rustup component add llvm-tools")
    with tempfile.TemporaryDirectory() as folder_name:
        output_folder = pathlib.Path(folder_name)
        piece_items = []
        for piece_name in PIECE_NAMES:
            piece_path = piece_folder / f"{piece_name}.elf"
            record_bytes, records_address = read_section(
                piece_path, ".nphp_count_data", output_folder
            )
            name_bytes, _ = read_section(piece_path, ".nphp_count_names", output_folder)
            piece_items.append((record_bytes, records_address, read_function_names(name_bytes)))
        # Each program next to the files its script includes: a copy.
        scripts_folder = output_folder / "comparison"
        shutil.copytree(comparison_folder, scripts_folder)
        script_paths = [
            scripts_folder / "script-overall.php",
            *sorted(scripts_folder.glob("script-epic-*.php")),
            *sorted(scripts_folder.glob("parts-epic-*/*.php")),
        ]
        profile_paths = []
        script_groups = []
        parts_groups = [[] for _ in PIECE_NAMES]
        for script_path in script_paths:
            program_path = script_path.with_suffix(".program")
            compile_result = subprocess.run(
                [nphp_path, "compile", "-n", script_path, "-o", program_path],
                capture_output=True,
                text=True,
            )
            if compile_result.returncode != 0:
                print(f"{script_path}: not compiled, left out", file=sys.stderr)
                continue
            add_count_memory(program_path)
            count_bytes = read_run_counts(program_path, script_path.parent)
            if not count_bytes:
                raise SystemExit(f"{script_path}: no counts")
            profile_paths.append(output_folder / f"{len(profile_paths)}.proftext")
            hot_groups = write_run_profile(count_bytes, piece_items, profile_paths[-1])
            if script_path.parent == scripts_folder:
                script_groups.append((script_path.name, hot_groups))
            else:
                for piece_index, hot_names in enumerate(hot_groups):
                    if PIECE_NAMES[piece_index] in PARTS_PIECES:
                        parts_groups[piece_index] += hot_names
            print(script_path.relative_to(scripts_folder))
        subprocess.run(
            [
                profile_tool,
                "merge",
                "--sparse",
                "-o",
                crate_folder / "runtime_profile.profdata",
                *profile_paths,
            ],
            check=True,
        )
    script_groups.append((PARTS_NAME, parts_groups))
    write_hot_list(script_groups, crate_folder / "hot_runtime_functions.txt")


def main():
    crate_folder = pathlib.Path(__file__).resolve().parent
    repository_folder = crate_folder.parent.parent
    target_folder = repository_folder / "target" / "count-build"
    subprocess.run(
        ["cargo", "build", "--release", "--target-dir", target_folder],
        check=True,
        cwd=repository_folder,
        env={**os.environ, "NPHP_COUNTS_RUNTIME": "1"},
    )
    release_folder = target_folder / "release"
    piece_folder = max(
        release_folder.glob("build/nphp-*/out/native_runtime.elf"),
        key=lambda piece_path: piece_path.stat().st_mtime,
    ).parent
    write_profile(
        release_folder / "nphp",
        piece_folder,
        repository_folder / "comparison",
        crate_folder,
    )


if __name__ == "__main__":
    main()
