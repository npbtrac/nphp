#!/bin/sh
# Writes the kept lists of what nphp lacks for the two reference sites
# again (comparison/site_check/wordpress.txt and laravel.txt), after a
# change that brings nphp something they use. Run from anywhere, once
# comparison/site_check/fetch_sites.sh has fetched the sites:
#
#   sh comparison/site_check/write_site_lists.sh
#
# crates/nphp/tests/site_list_test.rs fails when a list is not what nphp
# check prints.
set -eu
cd "$(dirname "$0")/../.."
cargo build --release
for site_name in wordpress laravel; do
    list_path=comparison/site_check/$site_name.txt
    # It ends with 1 while something is missing.
    exit_code=0
    target/release/nphp check "target/sites/$site_name" > "$list_path.new" || exit_code=$?
    if [ "$exit_code" -gt 1 ]; then
        rm "$list_path.new"
        echo "write_site_lists.sh: nphp check failed on $site_name" >&2
        exit 1
    fi
    mv "$list_path.new" "$list_path"
    echo "$list_path is written"
done
