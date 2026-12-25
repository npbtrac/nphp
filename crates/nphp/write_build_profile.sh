#!/bin/sh
# Writes crates/nphp/build_profile.profdata: how often each branch of nphp
# is taken while interpreter mode runs the comparison scripts. Every build
# reads it (.cargo/config.toml) to lay the hot paths out together and to
# keep them in the processor's registers; the code compiled is the same.
#
# Run it from anywhere in the repository after a change to the code
# interpreter mode spends its time in, and commit the file: a function
# changed since the profile was written is built with no profile, as it
# was before there was one.
#
# The interpreter's loop itself (run_instructions) is left out: with its
# counts the compiler kept the address of the step that runs on the stack,
# where every step then waited for it, and with none it keeps it in a
# register (found-names.php: 80 ms against 87).
#
# It needs llvm-profdata of the Rust the project is built with:
#   rustup component add llvm-tools
set -eu
cd "$(dirname "$0")/../.."
profile_tools="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin"
if [ ! -x "$profile_tools/llvm-profdata" ]; then
    echo "llvm-profdata is missing: rustup component add llvm-tools" >&2
    exit 1
fi
profile_folder="$PWD/target/profile-data"
rm -rf "$profile_folder"
# The flags of .cargo/config.toml, with the counting in place of the profile.
RUSTFLAGS="-C target-feature=+crt-static -C profile-generate=$profile_folder" \
    cargo build --release --target-dir target/profile-build
# One file for all the runs: each run adds its counts to it.
export LLVM_PROFILE_FILE="$profile_folder/nphp-%m.profraw"
for training_script in comparison/script-overall.php comparison/script-epic-*.php \
    comparison/parts-epic-*/*.php; do
    echo "$training_script"
    target/profile-build/release/nphp "$training_script" > /dev/null 2>&1 || true
done
# Only nphp's own counts: its build script wrote a file of its own.
"$profile_tools/llvm-profdata" merge --sparse --text \
    -o "$profile_folder/all.txt" "$profile_folder"/nphp-*.profraw
# A function's counts are a paragraph that starts with its name.
awk 'BEGIN { RS = ""; ORS = "\n\n" } !/^[^\n]*17ScriptInterpreter16run_instructions\n/' \
    "$profile_folder/all.txt" > "$profile_folder/kept.txt"
if grep -q "17ScriptInterpreter16run_instructions$" "$profile_folder/kept.txt"; then
    echo "the profile still has the interpreter's loop" >&2
    exit 1
fi
"$profile_tools/llvm-profdata" merge --sparse \
    -o crates/nphp/build_profile.profdata "$profile_folder/kept.txt"
ls -l crates/nphp/build_profile.profdata
