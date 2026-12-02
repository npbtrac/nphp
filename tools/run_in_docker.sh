#!/usr/bin/env bash
# Runs a command in nphp's test environment (docker/Dockerfile): the
# pinned reference PHP, Rust and Python, the same image CI uses. The
# checkout is mounted at its own path, and the command runs as you, so
# files it writes are yours.
#
#   tools/run_in_docker.sh cargo test
#   tools/run_in_docker.sh cargo build --release
#   tools/run_in_docker.sh python3 -I tools/compare_phpt.py --run --php php ...
#   tools/run_in_docker.sh bash          # a shell inside the environment
#
# Builds go to target/docker (Cargo's cache to target/docker-cargo-home), so
# they don't mix with builds on the host. The image is built the first
# time and again whenever a file in docker/ changes; NPHP_DOCKER_IMAGE
# names an image built elsewhere instead (CI does this).
set -euo pipefail

repo_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
# The tag is a hash of every file in docker/, so changing one rebuilds it.
docker_dir_hash=$(cd "$repo_dir/docker" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-12)
image_tag=${NPHP_DOCKER_IMAGE:-nphp-test:$docker_dir_hash}

if [[ $# -eq 0 ]]; then
    echo "usage: tools/run_in_docker.sh <command> [argument ...]" >&2
    exit 2
fi

if ! docker image inspect "$image_tag" >/dev/null 2>&1; then
    echo "Building the test environment image $image_tag (docker/Dockerfile)..." >&2
    docker build --tag "$image_tag" "$repo_dir/docker" >&2
fi

# Run from the same folder inside the container when it is in the checkout.
case "$PWD/" in
    "$repo_dir"/*) working_dir=$PWD ;;
    *) working_dir=$repo_dir ;;
esac

run_arg_items=(
    --rm --interactive
    --user "$(id -u):$(id -g)"
    --volume "$repo_dir:$repo_dir"
    # Your user and group names, for PHP's get_current_user(), posix_*().
    --volume /etc/passwd:/etc/passwd:ro
    --volume /etc/group:/etc/group:ro
    --workdir "$working_dir"
    --env "CARGO_HOME=$repo_dir/target/docker-cargo-home"
    --env "CARGO_TARGET_DIR=$repo_dir/target/docker"
)
if [[ -t 0 && -t 1 ]]; then
    run_arg_items+=(--tty)
fi
# Settings the tools read, passed through when set.
for setting_name in NPHP_TEST_MEMORY_LIMIT CARGO_TERM_COLOR RUST_BACKTRACE; do
    if [[ -n ${!setting_name:-} ]]; then
        run_arg_items+=(--env "$setting_name=${!setting_name}")
    fi
done
# GitHub Actions' job summary file lives outside the checkout.
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then
    summary_dir=$(dirname "$GITHUB_STEP_SUMMARY")
    run_arg_items+=(--volume "$summary_dir:$summary_dir" --env "GITHUB_STEP_SUMMARY=$GITHUB_STEP_SUMMARY")
fi

exec docker run "${run_arg_items[@]}" "$image_tag" "$@"
