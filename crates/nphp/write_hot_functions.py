"""Writes hot_functions.txt again for a release build of nphp.

The file lists the functions interpreter mode spends its time in, each
with where it starts in a 64-byte line of code (below 64), or in a page
of 4096 bytes counted from the start of the list (from 64 up); build.rs gives the list
to the linker for release builds, which puts them first in `.text`, in
this order. A line `pad <symbol>` is a small function of Rust's standard
library put between two of them, so that the next one starts where its
line says. When a listed function changes size, its pads must change:

    cargo build --release
    python3 crates/nphp/write_hot_functions.py target/release/nphp

keeps every function's offset, works out the pads again from the sizes
in that build, and writes the file. hot_functions_test checks a release
build against the file.

A pad of the list that is not on 16 bytes in the build takes less room
than planned: a comment `# no pad: <symbol>` keeps it out from then on,
as it may be on 16 bytes in the next build by chance.
"""

import pathlib
import subprocess
import sys

LINE_SIZE = 64
PAGE_SIZE = 4096
FUNCTION_ALIGNMENT = 16
UNFIT_MARK = "# no pad: "
# The room a pad takes: what is left of a line, or that and one line more.
SMALL_ROOMS = (16, 32, 48)
LARGE_ROOMS = (80, 96, 112)
LIST_PATH = pathlib.Path(__file__).with_name("hot_functions.txt")


def read_symbol_items(binary_path):
    """Each function symbol's address and size, by name."""
    nm_output = subprocess.run(
        ["nm", "-S", binary_path], capture_output=True, text=True, check=True
    ).stdout
    symbol_items = {}
    for nm_line in nm_output.splitlines():
        line_parts = nm_line.split()
        if len(line_parts) == 4 and line_parts[2] in "tTwW":
            symbol_items[line_parts[3]] = (int(line_parts[0], 16), int(line_parts[1], 16))
    return symbol_items


def find_pad_items(symbol_items, listed_names):
    """Small functions of Rust's own crates (whose code doesn't change
    with nphp's), by the room they take: 16, 32 or 48 bytes, or one
    64-byte line more (LARGE_ROOMS), for when a build has too few of the
    small ones. Only those that start on 16 bytes in this build: some
    are kept on fewer, and would take less room than planned. Run the
    script again on a build with the list it wrote until
    hot_functions_test passes."""
    pad_items = {room_size: [] for room_size in SMALL_ROOMS + LARGE_ROOMS}
    for symbol_name, (symbol_address, symbol_size) in sorted(symbol_items.items()):
        is_rust_library = symbol_name.startswith("_R") and any(
            crate_mark in symbol_name for crate_mark in ("4core", "5alloc", "3std")
        )
        # A local symbol's number (`drop.3128`) changes from one build to
        # the next: such a pad would be missing from the next build.
        has_build_number = "." in symbol_name
        if (
            is_rust_library
            and not has_build_number
            and "4nphp" not in symbol_name
            and 8 <= symbol_size <= max(LARGE_ROOMS)
            and symbol_address % FUNCTION_ALIGNMENT == 0
            and symbol_name not in listed_names
        ):
            room_size = -(-symbol_size // FUNCTION_ALIGNMENT) * FUNCTION_ALIGNMENT
            if room_size in pad_items:
                pad_items[room_size].append(symbol_name)
    return pad_items


def write_hot_functions(binary_path):
    """Writes the list again, with the pads the sizes in `binary_path` need."""
    header_lines = []
    hot_items = []
    listed_pads = []
    for list_line in LIST_PATH.read_text().splitlines():
        if list_line.startswith("#") or not list_line.strip():
            if not hot_items:
                header_lines.append(list_line)
            continue
        line_offset, symbol_name = list_line.split()
        if line_offset == "pad":
            listed_pads.append(symbol_name)
        else:
            hot_items.append((int(line_offset), symbol_name))
    symbol_items = read_symbol_items(binary_path)
    for symbol_name in listed_pads:
        if symbol_items.get(symbol_name, (0, 0))[0] % FUNCTION_ALIGNMENT:
            header_lines.append(UNFIT_MARK + symbol_name)
    unfit_names = {
        header_line.removeprefix(UNFIT_MARK)
        for header_line in header_lines
        if header_line.startswith(UNFIT_MARK)
    }
    listed_names = {symbol_name for _, symbol_name in hot_items} | unfit_names
    pad_items = find_pad_items(symbol_items, listed_names)
    output_lines = list(header_lines)
    code_offset = 0
    for wanted_offset, symbol_name in hot_items:
        if symbol_name not in symbol_items:
            sys.exit(f"{symbol_name} is not in {binary_path}: put in its caller?")
        # An offset below 64 is in a line of code; one from 64 up is in
        # a page of 4096 bytes, counted from the start of the list.
        gap_size = (wanted_offset - code_offset) % (LINE_SIZE if wanted_offset < LINE_SIZE else PAGE_SIZE)
        while gap_size:
            # The largest pad that fits and that the build still has: a
            # build with few pads of 48 bytes fills the room with smaller ones.
            pad_size = next(
                (
                    room_size
                    for room_size in sorted(SMALL_ROOMS, reverse=True)
                    if room_size <= gap_size and pad_items[room_size]
                ),
                None,
            )
            # No small pad is left for what remains: one pad that takes
            # it and a whole line of code more.
            if (
                pad_size is None
                and wanted_offset < LINE_SIZE
                and pad_items.get(gap_size + LINE_SIZE)
            ):
                pad_size = gap_size + LINE_SIZE
                gap_size += LINE_SIZE
            if (
                pad_size is None
                and wanted_offset < LINE_SIZE
                and any(pad_items[room_size] for room_size in SMALL_ROOMS)
            ):
                # A whole line more: 48 and 32 bytes move by 16 as well.
                gap_size += LINE_SIZE
                continue
            if pad_size is None:
                sys.exit(f"no pad of {gap_size} bytes or fewer left in {binary_path}")
            output_lines.append(f"pad {pad_items[pad_size].pop()}")
            code_offset += pad_size
            gap_size -= pad_size
        output_lines.append(f"{wanted_offset} {symbol_name}")
        symbol_size = symbol_items[symbol_name][1]
        code_offset = -(-(code_offset + symbol_size) // FUNCTION_ALIGNMENT) * FUNCTION_ALIGNMENT
    LIST_PATH.write_text("\n".join(output_lines) + "\n")


if __name__ == "__main__":
    write_hot_functions(sys.argv[1])
