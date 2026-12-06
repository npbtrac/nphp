#!/usr/bin/env bash
# Runs laravel/framework's own PHPUnit suite under PHP and under nphp, and
# compares the results test by test (see dev-docs/02-laravel-acceptance.md).
#
#   cargo build --release
#   tools/run_laravel_framework_suite.sh
#
# The first run clones laravel/framework at the version the test app uses
# into corpus/laravel-framework and installs its dev dependencies with
# Composer under PHP (network needed); later runs reuse the checkout.
# Every folder under tests/ (and every folder under tests/Integration/)
# runs as its own PHPUnit process, as the framework's own CI splits it, so
# that one crash only loses one folder.
#
# Both engines start with -n (no php.ini). PHP then loads, as shared
# extensions, only the ones nphp has, so that a test that needs an
# extension skips under both. Tests that need a service that isn't running
# (Redis, Memcached, DynamoDB, a MySQL or PostgreSQL server) skip under
# both.
#
# Settings:
#
#   PHP_BINARY_PATH     the reference PHP (default: php)
#   NPHP_BINARY         nphp (default: target/release/nphp)
#   FRAMEWORK_VERSION   the tag to clone (default: v13.44.1)
#   FRAMEWORK_DIR       an existing checkout to use instead of
#                       corpus/laravel-framework (with vendor/ installed)
#   COMPOSER_COMMAND    how to run Composer (default: composer, else
#                       "php corpus/composer.phar")
#   SUITE_FOLDERS       the folders to run (default: every one; for example
#                       "Support Integration/Database")
#   ENGINE_NAMES        which engines to run (default: "php nphp")
#
# The JUnit logs and outputs go to target/laravel_framework_suite/. The
# script exits with 1 when a test's result differs.
set -euo pipefail

repo_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
php_binary=${PHP_BINARY_PATH:-php}
nphp_binary=$(realpath "${NPHP_BINARY:-$repo_dir/target/release/nphp}")
framework_version=${FRAMEWORK_VERSION:-v13.44.1}
framework_dir=${FRAMEWORK_DIR:-$repo_dir/corpus/laravel-framework}
result_dir=$repo_dir/target/laravel_framework_suite

if [[ ! -d $framework_dir ]]; then
    mkdir -p "$(dirname "$framework_dir")"
    git clone --quiet --depth 1 --branch "$framework_version" \
        https://github.com/laravel/framework.git "$framework_dir"
fi
if [[ ! -f $framework_dir/vendor/autoload.php ]]; then
    if [[ -n ${COMPOSER_COMMAND:-} ]]; then
        composer_command=$COMPOSER_COMMAND
    elif command -v composer >/dev/null; then
        composer_command=composer
    else
        composer_command="$php_binary $repo_dir/corpus/composer.phar"
    fi
    (cd "$framework_dir" && $composer_command install --no-interaction --no-progress \
        --no-scripts --no-plugins --quiet)
fi

# PHP's arguments: -n, then every extension nphp has that this PHP builds
# as a shared library. mysqlnd, pdo and xml go first: others need them.
php_argument_items=(-n)
extension_directory=$("$php_binary" -n -r 'echo ini_get("extension_dir");')
php_module_items=$("$php_binary" -n -m | tr 'A-Z' 'a-z')
nphp_module_items=$("$nphp_binary" -n -m | tr 'A-Z' 'a-z' | grep -v '^\[' | grep -v '^$')
for module_name in mysqlnd pdo xml $nphp_module_items; do
    if grep -qx "$module_name" <<<"$php_module_items"; then
        continue
    fi
    if [[ -f $extension_directory/$module_name.so ]] &&
        [[ " ${php_argument_items[*]} " != *" extension=$module_name "* ]]; then
        php_argument_items+=(-d "extension=$module_name")
        php_module_items+=$'\n'$module_name
    fi
done

suite_folder_items=()
if [[ -n ${SUITE_FOLDERS:-} ]]; then
    read -r -a suite_folder_items <<<"$SUITE_FOLDERS"
else
    for folder_path in "$framework_dir"/tests/*/; do
        folder_name=$(basename "$folder_path")
        if [[ $folder_name == Integration ]]; then
            for integration_path in "$framework_dir"/tests/Integration/*/; do
                suite_folder_items+=("Integration/$(basename "$integration_path")")
            done
        else
            suite_folder_items+=("$folder_name")
        fi
    done
fi

run_suite() {
    local engine_name=$1
    shift
    local log_dir=$result_dir/$engine_name
    rm -rf "${log_dir:?}"
    mkdir -p "$log_dir"
    echo "Running laravel/framework's suite under $engine_name ($*)..." >&2
    local folder_name log_name
    for folder_name in "${suite_folder_items[@]}"; do
        log_name=${folder_name//\//_}
        (cd "$framework_dir" && "$@" vendor/bin/phpunit --no-progress \
            --log-junit "$log_dir/$log_name.xml" "tests/$folder_name" \
            >"$log_dir/$log_name.out" 2>&1) || true
        echo "  $folder_name: $(tail -n 1 "$log_dir/$log_name.out")" >&2
    done
}

mkdir -p "$result_dir"
for engine_name in ${ENGINE_NAMES:-php nphp}; do
    case $engine_name in
        php) run_suite php "$php_binary" "${php_argument_items[@]}" ;;
        nphp) run_suite nphp "$nphp_binary" -n ;;
        *) echo "unknown engine: $engine_name" >&2 && exit 2 ;;
    esac
done

python3 -I "$repo_dir/tools/compare_phpunit_results.py" --root "$framework_dir" \
    "$result_dir/php" "$result_dir/nphp"
