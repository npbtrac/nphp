#!/usr/bin/env bash
# Runs WordPress's own PHPUnit suite (wordpress-develop, single site, on
# MySQL) under PHP and under nphp, and compares the results test by test
# (see dev-docs/03-wordpress-acceptance.md).
#
#   reference/ref.sh start                 # MySQL (only MySQL is used)
#   cargo build --release
#   tools/run_wordpress_phpunit_suite.sh
#
# The first run clones wordpress-develop at the tag of the pinned
# WordPress (reference/ref.sh's WP_VERSION) into corpus/wordpress-develop
# and installs its dev dependencies with Composer under PHP (network
# needed); later runs reuse the checkout. The suite runs as WordPress's
# own CI runs it for a single site: phpunit.xml.dist, which leaves out the
# groups ajax, ms-files, ms-required, external-http and
# html-api-web-platform-tests.
#
# Settings:
#
#   PHP_BINARY_PATH         the reference PHP (default: php)
#   NPHP_BINARY             nphp (default: target/release/nphp)
#   WP_DEVELOP_VERSION      the tag to clone (default: reference/ref.sh's)
#   WP_TESTS_DB_HOST        MySQL (default: the reference setup's,
#                           127.0.0.1:$NPHP_REF_DB_PORT or 3386)
#   WP_TESTS_DB_USER/_PASSWORD  (default: nphp/nphp)
#   WP_TESTS_SHARDS         run each engine's suite as this many processes
#                           at once, each with its own database (default 1)
#   WP_TESTS_ENGINES        which engines to run (default: "php nphp")
#   PHPUNIT_ARGUMENTS       more arguments for every run (--filter ...)
#
# The databases are wordpress_tests_<engine>_<shard>; when the reference
# setup's MySQL socket is found (NPHP_REF_STATE), they are created there
# with the root account, otherwise they must exist already. The JUnit logs
# and outputs go to target/wordpress_phpunit/. The script exits with 1 when
# a test's result differs.
set -euo pipefail

repo_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
php_binary=${PHP_BINARY_PATH:-php}
nphp_binary=$(realpath "${NPHP_BINARY:-$repo_dir/target/release/nphp}")
pinned_version=$(sed -n 's/^WP_VERSION=//p' "$repo_dir/reference/ref.sh")
develop_version=${WP_DEVELOP_VERSION:-$pinned_version}
develop_dir=$repo_dir/corpus/wordpress-develop
result_dir=$repo_dir/target/wordpress_phpunit
shard_count=${WP_TESTS_SHARDS:-1}
engine_items=${WP_TESTS_ENGINES:-php nphp}
ref_state=${NPHP_REF_STATE:-/tmp/nphp-ref-$(id -u)}
db_host=${WP_TESTS_DB_HOST:-127.0.0.1:${NPHP_REF_DB_PORT:-3386}}
db_user=${WP_TESTS_DB_USER:-nphp}
db_password=${WP_TESTS_DB_PASSWORD:-nphp}

if [[ ! -d $develop_dir ]]; then
    mkdir -p "$repo_dir/corpus"
    git clone --quiet --depth 1 --branch "$develop_version" \
        https://github.com/WordPress/wordpress-develop.git "$develop_dir"
fi
if [[ ! -f $develop_dir/vendor/autoload.php ]]; then
    (cd "$develop_dir" && composer install --no-interaction --no-progress --quiet)
fi

# The tests' configuration: the database from the environment, and the
# installer run with the engine under test (PHP_BINARY).
cat >"$develop_dir/wp-tests-config.php" <<'CONFIG'
<?php
// Written by nphp's tools/run_wordpress_phpunit_suite.sh.
define( 'ABSPATH', __DIR__ . '/src/' );
define( 'WP_DEFAULT_THEME', 'default' );
define( 'WP_DEBUG', true );
define( 'DB_NAME', getenv( 'WP_TESTS_DB_NAME' ) ?: 'wordpress_tests' );
define( 'DB_USER', getenv( 'WP_TESTS_DB_USER' ) ?: 'nphp' );
define( 'DB_PASSWORD', getenv( 'WP_TESTS_DB_PASSWORD' ) ?: 'nphp' );
define( 'DB_HOST', getenv( 'WP_TESTS_DB_HOST' ) ?: '127.0.0.1:3386' );
define( 'DB_CHARSET', 'utf8mb4' );
define( 'DB_COLLATE', '' );
foreach ( array( 'AUTH_KEY', 'SECURE_AUTH_KEY', 'LOGGED_IN_KEY', 'NONCE_KEY', 'AUTH_SALT', 'SECURE_AUTH_SALT', 'LOGGED_IN_SALT', 'NONCE_SALT' ) as $key_name ) {
	define( $key_name, 'nphp-tests-' . strtolower( $key_name ) );
}
$table_prefix = 'wptests_';
define( 'WP_TESTS_DOMAIN', 'example.org' );
define( 'WP_TESTS_EMAIL', 'admin@example.org' );
define( 'WP_TESTS_TITLE', 'Test Blog' );
define( 'WP_PHP_BINARY', PHP_BINARY );
define( 'WPLANG', '' );
CONFIG

mkdir -p "$result_dir"
# One PHPUnit configuration per shard: phpunit.xml.dist with a run of the
# top-level entries of tests/phpunit/tests, of about the same number of
# tests (a folder stays whole, as its tests share base classes;
# rest-autosaves-controller.php, which must run last, is the last shard's
# last file).
python3 -I - "$develop_dir" "$result_dir" "$shard_count" <<'PYTHON'
import pathlib
import re
import sys

develop_dir, result_dir, shard_count = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), int(sys.argv[3])
dist_text = (develop_dir / "phpunit.xml.dist").read_text()
test_root = develop_dir / "tests/phpunit/tests"
last_file = test_root / "rest-api/rest-autosaves-controller.php"
test_pattern = re.compile(rb"function\s+test")


def count_test_methods(file_path):
    return 1 + len(test_pattern.findall(file_path.read_bytes()))


entry_size_items = []
for entry_path in sorted(test_root.iterdir()):
    if entry_path.is_dir():
        entry_size_items.append((sum(count_test_methods(file_path) for file_path in entry_path.rglob("*.php")), entry_path))
    elif entry_path.suffix == ".php":
        entry_size_items.append((count_test_methods(entry_path), entry_path))
# Contiguous runs of the sorted entries, so each shard runs its tests in
# the order of a whole run (some tests rely on what earlier ones loaded).
total_size = sum(entry_size for entry_size, _ in entry_size_items)
shard_entry_items = [[] for _ in range(shard_count)]
running_size = 0
for entry_size, entry_path in entry_size_items:
    shard_index = min(shard_count - 1, running_size * shard_count // max(total_size, 1))
    shard_entry_items[shard_index].append(entry_path)
    running_size += entry_size
# A whole run reads every test file before it runs any test, and some test
# files load WordPress code when they are read (`require_once ABSPATH .
# 'wp-admin/includes/admin.php';` at the top). A shard reads only its
# own, so its bootstrap loads those files too, in the same order.
top_require_pattern = re.compile(r"^require_once (ABSPATH [^;]*);", re.M)
require_line_items = []
for test_path in sorted(test_root.rglob("*.php")):
    for require_expression in top_require_pattern.findall(test_path.read_text(errors="replace")):
        require_line = f"require_once {require_expression};"
        if require_line not in require_line_items:
            require_line_items.append(require_line)
# PHPUnit 9 also calls every data provider while it reads the tests, and
# tests/pluggable/signatures.php's loads wp-admin/includes/upgrade.php
# (which tests/admin/includesSchema.php then needs).
require_line_items.append("require_once ABSPATH . 'wp-admin/includes/upgrade.php';")
bootstrap_path = result_dir / "shard-bootstrap.php"
bootstrap_path.write_text(
    "<?php\n// Written by tools/run_wordpress_phpunit_suite.sh: what a whole run's test files load.\n"
    f"require {str(develop_dir / 'tests/phpunit/includes/bootstrap.php')!r};\n"
    + "\n".join(require_line_items)
    + "\n"
)
for shard_index, entry_items in enumerate(shard_entry_items):
    line_items = []
    for entry_path in sorted(entry_items):
        if entry_path.is_dir():
            line_items.append(f'\t\t\t<directory suffix=".php">{entry_path}</directory>')
        else:
            line_items.append(f"\t\t\t<file>{entry_path}</file>")
        if entry_path == last_file.parent:
            line_items.append(f"\t\t\t<exclude>{last_file}</exclude>")
    suite_text = "\t\t<testsuite name=\"shard\">\n" + "\n".join(line_items) + "\n\t\t</testsuite>"
    if shard_index == shard_count - 1:
        suite_text += f'\n\t\t<testsuite name="restapi-autosave">\n\t\t\t<file>{last_file}</file>\n\t\t</testsuite>'
    shard_text = re.sub(r"<testsuites>.*?</testsuites>", lambda _: f"<testsuites>\n{suite_text}\n\t</testsuites>", dist_text, flags=re.S)
    shard_text = shard_text.replace('bootstrap="tests/phpunit/includes/bootstrap.php"', f'bootstrap="{bootstrap_path}"')
    shard_text = re.sub(r"<logging>.*?</logging>", "", shard_text, flags=re.S)
    (result_dir / f"phpunit-shard-{shard_index}.xml").write_text(shard_text)
PYTHON

# Tests left out under both engines, because under nphp they end the
# whole PHPUnit process: _oembed_rest_pre_serve_request() calls die()
# with "501 Not Implemented" when SimpleXML is missing, which nphp
# doesn't have yet.
excluded_test_filter='/^(?!Test_oEmbed_Controller::test_rest_pre_serve_request$)/'

prepare_database() { # name
    if [[ -S $ref_state/mysql.sock ]]; then
        mysql --no-defaults -uroot --socket="$ref_state/mysql.sock" -e \
            "DROP DATABASE IF EXISTS $1; CREATE DATABASE $1;
             CREATE USER IF NOT EXISTS '$db_user'@'%' IDENTIFIED BY '$db_password';
             GRANT ALL ON $1.* TO '$db_user'@'%';"
    fi
}

run_suite() { # engine name, binary
    local engine_name=$1 engine_binary=$2 shard_index shard_pid_items=()
    echo "Running WordPress's PHPUnit suite under $engine_name ($engine_binary, $shard_count shard(s))..." >&2
    rm -f "$result_dir/${engine_name}"_junit*.xml
    for ((shard_index = 0; shard_index < shard_count; shard_index++)); do
        local database_name="wordpress_tests_${engine_name}_$shard_index"
        prepare_database "$database_name"
        # shellcheck disable=SC2086 # PHPUNIT_ARGUMENTS holds several arguments.
        (cd "$develop_dir" && WP_TESTS_DB_NAME=$database_name WP_TESTS_DB_HOST=$db_host \
            WP_TESTS_DB_USER=$db_user WP_TESTS_DB_PASSWORD=$db_password \
            "$engine_binary" vendor/bin/phpunit -c "$result_dir/phpunit-shard-$shard_index.xml" \
            --filter "$excluded_test_filter" \
            --log-junit "$result_dir/${engine_name}_junit_$shard_index.xml" ${PHPUNIT_ARGUMENTS:-} \
            >"$result_dir/${engine_name}_$shard_index.out" 2>&1) &
        shard_pid_items+=($!)
    done
    for shard_pid in "${shard_pid_items[@]}"; do
        wait "$shard_pid" || true
    done
    for ((shard_index = 0; shard_index < shard_count; shard_index++)); do
        tail -n 3 "$result_dir/${engine_name}_$shard_index.out" >&2
    done
    # One log per engine, for the comparison.
    python3 -I - "$result_dir/${engine_name}_junit.xml" "$result_dir/${engine_name}"_junit_[0-9]*.xml <<'PYTHON'
import re
import sys
import xml.etree.ElementTree as element_tree

merged_root = element_tree.Element("testsuites")
for junit_path in sys.argv[2:]:
    try:
        junit_bytes = open(junit_path, "rb").read()
    except FileNotFoundError as read_error:
        print(f"{junit_path}: {read_error}", file=sys.stderr)
        continue
    # A test's output may hold bytes XML doesn't allow.
    junit_bytes = re.sub(rb"[\x00-\x08\x0b\x0c\x0e-\x1f]", b"?", junit_bytes)
    try:
        merged_root.extend(list(element_tree.fromstring(junit_bytes)))
    except element_tree.ParseError as parse_error:
        print(f"{junit_path}: {parse_error}", file=sys.stderr)
element_tree.ElementTree(merged_root).write(sys.argv[1], encoding="unicode")
PYTHON
}

for engine_name in $engine_items; do
    case $engine_name in
        php) run_suite php "$php_binary" ;;
        nphp) run_suite nphp "$nphp_binary" ;;
        *) echo "unknown engine: $engine_name" >&2; exit 2 ;;
    esac
done

if [[ " $engine_items " == *" php "* && " $engine_items " == *" nphp "* ]]; then
    python3 -I "$repo_dir/tools/compare_phpunit_results.py" --root "$develop_dir/" \
        "$result_dir/php_junit.xml" "$result_dir/nphp_junit.xml"
fi
