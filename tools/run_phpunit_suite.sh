#!/usr/bin/env bash
# Runs PHPUnit's own test suite (unit and end-to-end) under PHP and under
# nphp, and compares the results test by test (see
# dev-docs/09-phpunit-suite.md).
#
#   tools/run_phpunit_suite.sh                     # php on PATH, target/release/nphp
#   NPHP_BINARY=target/docker/release/nphp tools/run_in_docker.sh tools/run_phpunit_suite.sh
#
# The first run clones PHPUnit at the version Laravel uses into
# corpus/phpunit (network needed) and installs its dev dependencies with
# Composer under PHP; later runs reuse the checkout. Settings:
#
#   PHP_BINARY_PATH   the reference PHP (default: php)
#   NPHP_BINARY       nphp (default: target/release/nphp)
#   PHPUNIT_VERSION   the tag to clone (default: 12.5.45, Laravel 13's)
#   COMPOSER_COMMAND  how to run Composer (default: composer, else
#                     "php corpus/composer.phar" when that file exists)
#   PHPUNIT_ARGUMENTS more arguments for both runs (--testsuite unit, ...)
#
# The JUnit logs and outputs go to target/phpunit_suite/. The script exits
# with 1 when a test's result differs.
set -euo pipefail

repo_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
php_binary=${PHP_BINARY_PATH:-php}
nphp_binary=$(realpath "${NPHP_BINARY:-$repo_dir/target/release/nphp}")
phpunit_version=${PHPUNIT_VERSION:-12.5.45}
phpunit_dir=$repo_dir/corpus/phpunit
result_dir=$repo_dir/target/phpunit_suite

if [[ ! -d $phpunit_dir ]]; then
    mkdir -p "$repo_dir/corpus"
    git clone --quiet --depth 1 --branch "$phpunit_version" \
        https://github.com/sebastianbergmann/phpunit.git "$phpunit_dir"
fi
if [[ ! -f $phpunit_dir/vendor/autoload.php ]]; then
    if [[ -n ${COMPOSER_COMMAND:-} ]]; then
        composer_command=$COMPOSER_COMMAND
    elif command -v composer >/dev/null; then
        composer_command=composer
    else
        composer_command="$php_binary $repo_dir/corpus/composer.phar"
    fi
    (cd "$phpunit_dir" && $composer_command install --no-interaction --no-progress --quiet)
fi

mkdir -p "$result_dir"
# nphp reads the php.ini the reference PHP reads (the official image's
# /usr/local/etc/php is nphp's default; a distribution's PHP keeps its own
# elsewhere), so that both run with the same settings.
if [[ -z ${PHPRC:-} ]]; then
    loaded_ini=$("$php_binary" -r 'echo php_ini_loaded_file() ?: "";')
    scan_dir=$("$php_binary" -r 'echo PHP_CONFIG_FILE_SCAN_DIR;')
    if [[ -n $loaded_ini ]]; then
        export PHPRC=$loaded_ini
        export PHP_INI_SCAN_DIR=${PHP_INI_SCAN_DIR-$scan_dir}
    fi
fi
# shellcheck disable=SC2086 # PHPUNIT_ARGUMENTS holds several arguments.
run_suite() {
    local engine_name=$1 engine_binary=$2
    echo "Running PHPUnit's suite under $engine_name ($engine_binary)..." >&2
    (cd "$phpunit_dir" && "$engine_binary" ./phpunit --no-progress \
        --log-junit "$result_dir/${engine_name}_junit.xml" ${PHPUNIT_ARGUMENTS:-} \
        >"$result_dir/$engine_name.out" 2>&1) || true
    tail -n 1 "$result_dir/$engine_name.out" >&2
}
run_suite php "$php_binary"
run_suite nphp "$nphp_binary"

python3 -I "$repo_dir/tools/compare_phpunit_results.py" --root "$phpunit_dir" \
    "$result_dir/php_junit.xml" "$result_dir/nphp_junit.xml"
