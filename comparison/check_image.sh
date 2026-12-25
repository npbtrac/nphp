#!/bin/sh
# Checks the comparison image (docker/Dockerfile): each pinned version is
# the one it should be (PHP-FPM's included), PHP runs with no OPcache and no JIT, and PHP gives
# right answers for the comparison's scripts. Run inside the image, from the
# repository's root:
#
#   docker run --rm -v "$PWD:/work" nphp-comparison sh comparison/check_image.sh
#
# Exits with 1 at the first wrong thing. Timing is story 8's comparison
# (crates/nphp/tests/php_comparison_test.rs).
set -eu

fail_check() {
    echo "check_image.sh: $1" >&2
    exit 1
}

expect_line() {
    actual_text=$1
    expected_text=$2
    label_text=$3
    case "$actual_text" in
        *"$expected_text"*) echo "ok: $label_text: $expected_text" ;;
        *) fail_check "$label_text is \"$actual_text\", not \"$expected_text\"" ;;
    esac
}

expect_line "$(php -n -r 'echo PHP_VERSION;')" "8.5.13" "PHP"
expect_line "$(php -n -r 'echo var_export(function_exists("opcache_get_status") ? opcache_get_status() : false, true), " jit=", ini_get("opcache.jit");')" "false jit=disable" "php -n's OPcache and JIT"
expect_line "$(php-fpm -n -v | head -n 1)" "PHP 8.5.13 (fpm-fcgi)" "PHP-FPM"
expect_line "$(rustc --version)" "rustc 1.99.1 " "Rust"
expect_line "$(cargo clippy --version)" "clippy" "clippy"
expect_line "$(apache2 -v | head -n 1)" "Apache/2.4.71" "Apache"
expect_line "$(nginx -v 2>&1)" "nginx/1.26.3" "nginx"
expect_line "$(dpkg-query -W -f '${Version}' apache2 nginx)" "2.4.71-1~deb13u11.26.3-3+deb13u10" "the Debian packages"

# The scripts of the comparison count each total in two ways: after the
# line "totals", the numbers of a line are the same, and the last line is
# the number of turns, or of files included. What a script prints after
# its totals (a function for the end) is not a total.
for script_name in script-epic-12.php script-epic-12-include.php script-epic-13.php script-epic-14.php script-epic-15.php script-epic-16.php script-epic-17.php script-epic-20.php script-overall.php; do
    case "$script_name" in
        *-include.php) expected_count=100 ;;
        *) expected_count=1000000 ;;
    esac
    total_text=$(cd comparison && php -n "$script_name" | sed '1,/^totals$/d' | grep -E '^-?[0-9]')
    for total_line in $(printf '%s\n' "$total_text" | tr ' ' ':'); do
        if [ "${total_line%%:*}" != "${total_line##*:}" ]; then
            fail_check "php -n $script_name: two ways of one total differ: $total_line"
        fi
    done
    if [ "${total_line%%:*}" != "$expected_count" ]; then
        fail_check "php -n $script_name printed \"$total_text\", not $expected_count"
    fi
    echo "ok: php -n $script_name: ${total_line%%:*}"
done

# script-web.php prints "<strong> Value is ", a sum from 2 to 200, and "1".
page_text=$(cd comparison && php -n script-web.php)
sum_text=${page_text#"<strong> Value is "}
sum_text=${sum_text%1}
case "$page_text" in
    "<strong> Value is "*1) ;;
    *) fail_check "script-web.php printed \"$page_text\"" ;;
esac
case "$sum_text" in
    '' | *[!0-9]*) fail_check "script-web.php printed \"$page_text\"" ;;
esac
if [ "$sum_text" -lt 2 ] || [ "$sum_text" -gt 200 ]; then
    fail_check "script-web.php printed \"$page_text\", a sum out of range"
fi
echo "ok: php -n script-web.php: $page_text"
