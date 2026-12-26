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
# The interpreter's loop itself (run_instructions) is in it again: epic 18,
# story 6 left it out (found-names.php took 80 ms against 87), and with
# the jump settings of .cargo/config.toml (improvement 18.3) it is the
# other way round: script-overall.php takes 7% less time with it.
#
# The three loops of numbers (turn_number_steps) keep the counts they had
# before epic 19, story 5 let a long loop with few closures stay in the wide
# one: with the counts written after it, the compiler kept the address of the
# wide loop's steps in memory, and script-overall.php took 3% longer with the
# same code. After writing the profile, look at the code from one step to the
# next in that loop: when it reads the stack, keep those counts again, with
# `llvm-profdata merge --function=turn_number_steps` of the file before and
# `--no-function=turn_number_steps` of the new one, merged into one.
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
"$profile_tools/llvm-profdata" merge --sparse \
    -o crates/nphp/build_profile.profdata "$profile_folder"/nphp-*.profraw
ls -l crates/nphp/build_profile.profdata
