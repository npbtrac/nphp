#!/bin/sh
# Checks the comparison image (docker/Dockerfile): each pinned version is
# the one it should be (PHP-FPM's included), PHP runs with no OPcache and no JIT, and PHP gives
# right answers for Scripts 1, 2 and 4. Run inside the image, from the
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

# Script 1 prints one whole number from 25,000,000 to 250,000,000.
sum_text=$(php -n comparison/script1/loop_sum.php)
case "$sum_text" in
    '' | *[!0-9]*) fail_check "php -n loop_sum.php printed \"$sum_text\", not a whole number" ;;
esac
if [ "$sum_text" -lt 25000000 ] || [ "$sum_text" -gt 250000000 ]; then
    fail_check "php -n loop_sum.php printed $sum_text, out of range"
fi
echo "ok: php -n loop_sum.php: $sum_text"

# Script 4 (epic 14; since epic 16, everything epics 12 to 16 built, in
# each of 100,000 turns, done once by the turn and once by code from
# eval) prints Script 3's numbers for both, "100000 612500.5 n9"; then
# how many turns found their own file (code from eval has a file of its
# own), the memory limit it set, the sum of its recursion, of its eval
# and of its included file, how many times its memory stayed under 8 MB,
# how many of its labels start with an n, the sum of its turns' number / 8
# as whole numbers, and how many times isset and empty said yes of a
# variable only some turns give a value; whether its peak of memory
# stayed under 8 MB; its notice, with its file's full path and its line;
# and the count of messages its handler took, once for the function the
# turn gave for the end and once for the one code from eval gave.
script4_text=$(php -n comparison/script4/call_function.php)
script4_expected=$(printf '100000 612500.5 n9\n100000 16M 300000 599990 199998 200000 103178560 1266666 200000 1249900000 66668 166666 1200000\npeak under 8 MB\n\nNotice: done in %s on line 223\nmessages: 400000\nmessages: 400000' \
    "$(realpath comparison/script4/call_function.php)")
if [ "$script4_text" != "$script4_expected" ]; then
    fail_check "php -n call_function.php printed \"$script4_text\""
fi
echo "ok: php -n call_function.php: $script4_text"

# Script 2 prints "<strong> Value is ", a sum from 2 to 200, and "1".
script2_text=$(cd comparison/script2 && php -n index.php)
sum_text=${script2_text#"<strong> Value is "}
sum_text=${sum_text%1}
case "$script2_text" in
    "<strong> Value is "*1) ;;
    *) fail_check "Script 2 printed \"$script2_text\"" ;;
esac
case "$sum_text" in
    '' | *[!0-9]*) fail_check "Script 2 printed \"$script2_text\"" ;;
esac
if [ "$sum_text" -lt 2 ] || [ "$sum_text" -gt 200 ]; then
    fail_check "Script 2 printed \"$script2_text\", a sum out of range"
fi
echo "ok: php -n index.php: $script2_text"
