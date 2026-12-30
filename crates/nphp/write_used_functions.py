"""Writes used_functions.txt and used_runtime_functions.txt again for a
release build of nphp.

The first lists the functions of nphp that running scripts takes: those
of the script nearest to its memory limit (NEAREST_SCRIPT) first, then
those of the script that has every epic's lines (WHOLE_SCRIPT), then those
most scripts take; the second, those of the runtime's pieces that
compiled programs take, in two parts: after the line RARE_LINE, those
that of the measured scripts only NEAREST_SCRIPT takes (it has no loop: each
runs a few times, and its limit is the memory), those that only the scripts
of same_output/ take, and then those no script takes, which build.rs has
the compiler make small and not fast. build.rs gives them to the linker (the first
after hot_functions.txt), so they stand together in the code: Linux maps a
program's file 64 KiB at a time around each page that is used, so
functions spread over the whole code (among the compiler and the web
server) held more than 1 MiB of it for each script. Used code that is
not in a list, or a listed function that is gone, costs only memory.

    cargo build --release
    python3 crates/nphp/write_used_functions.py target/release/nphp
    cargo build --release
    python3 crates/nphp/write_used_functions.py target/release/nphp --keep-parts
    cargo build --release
    python3 crates/nphp/write_used_functions.py target/release/nphp --keep-parts
    cargo build --release

The second part of the list says how a function is compiled, so a new list
changes which functions the compiler copies into others, and the next
build has some that no run reached before: a few small ones far from the
rest held 384 KiB of a program that includes files. `--keep-parts` leaves
each function of the runtime in its part, only puts them in order again for
the build it is given, and forgets none: without the ones that build had
no more, the next one had them again. The first time it still finds some
that are new, the second time next to none; go on until it writes the list
it found (in epic 21 the fifth time: before, one function of 15 KiB stood
alone in one build, in the next another).

runs scripts of comparison/ (the loops of the measured ones cut to a few
turns) in both modes with a breakpoint at the start of every function,
and notes those that are reached. Linux on x86-64 only.
"""

import collections
import ctypes
import os
import pathlib
import re
import subprocess
import sys
import tempfile

LIST_PATH = pathlib.Path(__file__).with_name("used_functions.txt")
RUNTIME_LIST_PATH = pathlib.Path(__file__).with_name("used_runtime_functions.txt")
PIECE_NAMES = ("native_runtime", "names_runtime", "types_runtime", "eval_runtime")
COMPARISON_FOLDER = pathlib.Path(__file__).resolve().parents[2] / "comparison"
TURN_COUNT = 60
RARE_LINE = "# rare: no measured loop takes those from here on."
FAR_LINE = "# far: the script nearest to its limit takes none from here on."
# The script with the least room under its memory limit: what it takes
# stands together, before what only others take.
NEAREST_SCRIPT = "script-epic-12-include.php"
# Runs the most of nphp in one run. It runs with all its turns here: some of
# its lines only have a turn in a thousand.
WHOLE_SCRIPT = "script-overall.php"
# Parts with loops whose steps no whole script has.
MEASURED_PARTS = (COMPARISON_FOLDER / "parts-epic-19/links-in-eval.php",)

PTRACE_TRACEME = 0
PTRACE_CONT = 7
PTRACE_GETREGS = 12
PTRACE_SETREGS = 13
PTRACE_SETOPTIONS = 0x4200
PTRACE_O_TRACECLONE = 0x8
PTRACE_O_EXITKILL = 0x100000
WAIT_ALL_THREADS = 0x40000000
TRAP_SIGNAL = 5
STOP_SIGNAL = 19
BREAKPOINT_BYTE = b"\xcc"
# In the registers PTRACE_GETREGS gives, 27 numbers of 64 bits.
REGISTER_COUNT = 27
INSTRUCTION_REGISTER = 16

system_library = ctypes.CDLL(None, use_errno=True)
system_library.ptrace.restype = ctypes.c_long
system_library.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]


def trace_process(trace_request, thread_id, trace_address=None, trace_value=None):
    if system_library.ptrace(trace_request, thread_id, trace_address, trace_value) < 0:
        raise OSError(ctypes.get_errno(), f"ptrace({trace_request:#x})")


def read_function_items(binary_path):
    """The name of each function, by its address in the program's file."""
    nm_output = subprocess.run(
        ["nm", "-S", binary_path], capture_output=True, text=True, check=True
    ).stdout
    function_items = {}
    for nm_line in nm_output.splitlines():
        line_parts = nm_line.split()
        if (
            len(line_parts) == 4
            and line_parts[2] in "tTwW"
            # What functions share is numbered anew in each build, and
            # build.rs finds it by this name.
            and not line_parts[3].startswith("OUTLINED_FUNCTION_")
            # The part of a function that no measured run took, which
            # build.rs has the compiler put apart.
            and not line_parts[3].endswith(".cold")
        ):
            function_items[int(line_parts[0], 16)] = line_parts[3]
    return function_items


def find_load_address(process_id, binary_path):
    """Where the program's file starts in the process."""
    binary_name = str(pathlib.Path(binary_path).resolve())
    for map_line in pathlib.Path(f"/proc/{process_id}/maps").read_text().splitlines():
        if map_line.endswith(binary_name):
            return int(map_line.split("-")[0], 16)
    raise RuntimeError(f"{binary_name} is not in the process")


def find_reached_items(run_arguments, function_items, working_folder, is_compiled=False):
    """The addresses, in the program's file, of the functions a run reaches."""
    process_id = os.fork()
    if process_id == 0:
        os.chdir(working_folder)
        null_output = os.open("/dev/null", os.O_WRONLY)
        os.dup2(null_output, 1)
        os.dup2(null_output, 2)
        trace_process(PTRACE_TRACEME, 0)
        os.execv(run_arguments[0], run_arguments)
    os.waitpid(process_id, 0)
    trace_process(PTRACE_SETOPTIONS, process_id, None, PTRACE_O_TRACECLONE | PTRACE_O_EXITKILL)
    # A compiled program is always loaded at the same addresses, which its
    # pieces are linked at.
    load_address = 0 if is_compiled else find_load_address(process_id, run_arguments[0])
    reached_items = set()
    with open(f"/proc/{process_id}/mem", "r+b", buffering=0) as process_memory:
        first_bytes = {}
        for file_address in function_items:
            process_memory.seek(load_address + file_address)
            try:
                first_bytes[file_address] = process_memory.read(1)
            except OSError:
                # A piece this program doesn't carry.
                continue
            process_memory.seek(load_address + file_address)
            process_memory.write(BREAKPOINT_BYTE)
        trace_process(PTRACE_CONT, process_id)
        while True:
            thread_id, wait_status = os.waitpid(-1, WAIT_ALL_THREADS)
            if not os.WIFSTOPPED(wait_status):
                if thread_id == process_id:
                    return reached_items
                continue
            passed_signal = os.WSTOPSIG(wait_status)
            if passed_signal == TRAP_SIGNAL and wait_status >> 16 == 0:
                register_items = (ctypes.c_ulonglong * REGISTER_COUNT)()
                trace_process(PTRACE_GETREGS, thread_id, None, register_items)
                file_address = register_items[INSTRUCTION_REGISTER] - 1 - load_address
                if file_address in first_bytes:
                    # The function goes on as it is, and stops no more.
                    process_memory.seek(load_address + file_address)
                    process_memory.write(first_bytes[file_address])
                    register_items[INSTRUCTION_REGISTER] -= 1
                    trace_process(PTRACE_SETREGS, thread_id, None, register_items)
                    reached_items.add(file_address)
            if passed_signal in (TRAP_SIGNAL, STOP_SIGNAL):
                passed_signal = None
            trace_process(PTRACE_CONT, thread_id, None, passed_signal)


def copy_scripts(script_folder):
    """The scripts to run, in a folder of their own: the measured ones,
    with few turns, then those whose output must be PHP's."""
    os.symlink(COMPARISON_FOLDER / "parts-epic-12-include", script_folder / "parts-epic-12-include")
    measured_items = []
    source_items = sorted(COMPARISON_FOLDER.glob("script-*.php"))
    for source_path in [*source_items, *MEASURED_PARTS]:
        if source_path.name == "script-web.php":
            continue
        script_text = source_path.read_text()
        copy_path = script_folder / source_path.name
        copy_path.write_text(re.sub(r"< 10{5,6};", f"< {TURN_COUNT};", script_text))
        measured_items.append(copy_path)
    return measured_items, sorted((COMPARISON_FOLDER / "same_output").glob("*.php"))


def find_piece_functions(binary_path):
    """The functions of the runtime's pieces this build of nphp carries."""
    build_folder = pathlib.Path(binary_path).parent / "build"
    output_folder = max(
        (piece_path.parent for piece_path in build_folder.glob("nphp-*/out/eval_runtime.elf")),
        key=lambda folder_path: (folder_path / "eval_runtime.elf").stat().st_mtime,
    )
    piece_functions = {}
    for piece_name in PIECE_NAMES:
        piece_functions.update(read_function_items(output_folder / f"{piece_name}.elf"))
    return piece_functions


def read_part_names(list_path):
    """The names the list has before RARE_LINE, and those after it."""
    measured_text, _, rare_text = list_path.read_text().partition(RARE_LINE)
    return [
        [name for name in part_text.splitlines() if name and not name.startswith("#")]
        for part_text in (measured_text, rare_text)
    ]


def write_list(list_path, function_items, use_counts, is_in_parts=False, keeps_parts=False):
    """Writes the names of the functions used: what NEAREST_SCRIPT takes
    first, then what WHOLE_SCRIPT takes, then what most measured scripts
    take, what only another takes last. When the list `is_in_parts`, those no loop takes come after
    RARE_LINE, and those nothing takes too. When it `keeps_parts`, those
    before that line are the ones that are there now, and no name is lost."""
    header_lines = [
        list_line
        for list_line in list_path.read_text().splitlines()
        if list_line.startswith("#") and not list_line.startswith(("# rare", "# far"))
    ]
    nearest_counts, measured_counts, other_counts, whole_counts = use_counts
    # Those a loop takes: any measured script but NEAREST_SCRIPT.
    looped_items = {
        file_address
        for file_address, script_count in measured_counts.items()
        if script_count > nearest_counts[file_address]
    }
    kept_names, rare_names = read_part_names(list_path) if keeps_parts else ([], [])
    if keeps_parts:
        name_items = set(kept_names)
        looped_items = {
            file_address
            for file_address in set(measured_counts) | set(other_counts)
            if function_items[file_address] in name_items
        }
    used_items = sorted(
        set(measured_counts) | set(other_counts) | set(whole_counts),
        key=lambda file_address: (
            is_in_parts and file_address not in looped_items,
            -nearest_counts[file_address],
            -whole_counts[file_address],
            -measured_counts[file_address],
            -other_counts[file_address],
            function_items[file_address],
        ),
    )
    list_lines = header_lines + [function_items[file_address] for file_address in used_items]
    if is_in_parts:
        # Those no script reached this time stay in their part.
        looped_names = {function_items[file_address] for file_address in looped_items}
        left_names = [name for name in kept_names if name not in looped_names]
        looped_count = len(header_lines) + len(looped_items)
        list_lines[looped_count:looped_count] = left_names
        list_lines += sorted(
            {
                function_name
                for file_address, function_name in function_items.items()
                if file_address not in measured_counts and file_address not in other_counts
            }
            - set(list_lines)
        )
        # What the build before had and this one copied into others: with
        # its name gone, the next build would have it again.
        gone_names = set(rare_names) - set(list_lines) - set(function_items.values())
        rare_start = len(header_lines) + len(used_items) + len(left_names)
        list_lines[rare_start:rare_start] = [name for name in rare_names if name in gone_names]
        list_lines.insert(looped_count + len(left_names), RARE_LINE)
        # In both parts, those the nearest script takes are the first.
        nearest_items = [address for address in used_items if nearest_counts[address]]
        looped_nearest = sum(address in looped_items for address in nearest_items)
        rare_index = list_lines.index(RARE_LINE)
        rare_nearest = len(nearest_items) - looped_nearest
        list_lines.insert(rare_index + 1 + rare_nearest, FAR_LINE)
        list_lines.insert(len(header_lines) + looped_nearest, FAR_LINE)
    list_path.write_text("\n".join(list_lines) + "\n")
    print(f"{list_path.name}: {len(used_items)} functions of {len(function_items)}")


def write_used_functions(binary_path, keeps_parts):
    binary_path = str(pathlib.Path(binary_path).resolve())
    function_items = read_function_items(binary_path)
    piece_functions = find_piece_functions(binary_path)
    use_counts = [collections.Counter() for _ in range(4)]
    piece_counts = [collections.Counter() for _ in range(4)]
    with tempfile.TemporaryDirectory() as folder_name:
        script_groups = copy_scripts(pathlib.Path(folder_name))
        program_path = pathlib.Path(folder_name) / "compiled_program"
        for script_group, script_items in enumerate(script_groups, start=1):
            for script_path in script_items:
                # NEAREST_SCRIPT is measured, and counts apart too.
                is_nearest = script_path.name == NEAREST_SCRIPT
                group_numbers = [0, script_group] if is_nearest else [script_group]
                run_arguments = [binary_path, "-n", str(script_path)]
                reached_items = find_reached_items(
                    run_arguments, function_items, script_path.parent
                )
                for group_number in group_numbers:
                    use_counts[group_number].update(reached_items)
                compile_result = subprocess.run(
                    [binary_path, "compile", "-n", str(script_path), "-o", str(program_path)],
                    capture_output=True,
                )
                if compile_result.returncode != 0:
                    continue
                run_arguments = [str(program_path), "--root", str(script_path.parent)]
                reached_items = find_reached_items(
                    run_arguments, piece_functions, script_path.parent, True
                )
                for group_number in group_numbers:
                    piece_counts[group_number].update(reached_items)
    whole_path = COMPARISON_FOLDER / WHOLE_SCRIPT
    # Only the interpreter's list needs it: the runtime's has parts of its own.
    run_arguments = [binary_path, "-n", str(whole_path)]
    use_counts[3].update(find_reached_items(run_arguments, function_items, COMPARISON_FOLDER))
    write_list(LIST_PATH, function_items, use_counts)
    write_list(RUNTIME_LIST_PATH, piece_functions, piece_counts, True, keeps_parts)


if __name__ == "__main__":
    write_used_functions(sys.argv[1], "--keep-parts" in sys.argv[2:])
