<?php
// Epic 20, story 6: calls of the functions on numbers whose values
// change their type from turn to turn, so that the short way of a call
// and the long way with its conversions take turns; calls inside calls,
// in conditions, by name, through call_user_func and in eval; and rows
// of numbers from a seed.
function show_value($shown_value) {
    if ($shown_value === true) { echo 'true '; } elseif ($shown_value === false) { echo 'false '; } else { echo $shown_value, $shown_value === (string) $shown_value ? '" ' : ' '; }
}
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $turn_kind = $turn_index % 6;
    $first_value = $turn_index * 37 - 900;
    $second_value = $turn_index % 7 + 1;
    if ($turn_kind == 1) { $first_value = $first_value / 8; }
    if ($turn_kind == 2) { $first_value = (string) $first_value; }
    if ($turn_kind == 3) { $second_value = $second_value + 0.5; }
    if ($turn_kind == 4) { $first_value = $first_value > 0; }
    if ($turn_kind == 5) { $second_value = '3'; }
    show_value(abs($first_value));
    show_value(floor($first_value));
    show_value(ceil($first_value));
    show_value(round($first_value));
    show_value(round($first_value / 7, 2));
    show_value(round($first_value / 7, -1));
    show_value(sqrt(abs($first_value)));
    show_value(intdiv((int) $first_value, (int) $second_value));
    show_value(fmod($first_value, $second_value));
    show_value(fdiv($first_value, $second_value - $second_value));
    show_value(hypot($first_value, $second_value));
    show_value(pow($first_value, 2));
    show_value(pow($second_value, $second_value));
    show_value(fpow($second_value, 0.5));
    show_value(min($first_value, $second_value));
    show_value(max($first_value, $second_value));
    show_value(min($first_value, $second_value, 2));
    show_value(max($first_value, $second_value, 2, '5'));
    show_value(exp($first_value / 100));
    show_value(log($second_value));
    show_value(log($second_value, 2));
    show_value(log10($second_value));
    show_value(is_nan(fdiv($turn_kind, 0) - fdiv(1, 0)));
    show_value(is_infinite(fdiv($first_value, 0)));
    show_value(is_finite($first_value));
    show_value(dechex((int) $first_value));
    show_value(decbin((int) $first_value & 0xFFF));
    show_value(decoct((int) $first_value));
    show_value(hexdec(dechex((int) $first_value)) - bindec(decbin((int) $first_value)));
    show_value(octdec(decoct($turn_index * 9999)));
    show_value(base_convert($turn_index * 9999, 10, 36));
    show_value(deg2rad($first_value));
    show_value(rad2deg($second_value));
    if (abs($first_value) > 500 && !is_nan(sqrt($second_value)) || round($second_value) == 2) { echo 'far '; }
    // The target is one of the values.
    $second_value = max($second_value, abs($second_value - 4));
    $first_value = abs($first_value);
    $first_value = min($first_value, $first_value);
    echo $first_value, ' ', $second_value, "\n";
}
show_calls('abs', -5);
show_calls('sqrt', 2);
show_calls('is_nan', NAN);
show_calls('decbin', 10);
function show_calls($function_name, $given_value) {
    show_value($function_name($given_value));
    show_value(call_user_func($function_name, $given_value));
    show_value(eval("return $function_name(\$given_value);"));
    echo function_exists($function_name), is_callable($function_name), "\n";
}
echo call_user_func('max', 3, 9, 4), ' ', call_user_func('min', '3', 3), ' ', eval('return round(2.5) + max(1, 2.5);'), "\n";
echo max('abc', 0), min('abc', 0), max('10', 9.5), min(null, -1), max(true, 5), max(1, '1'), max('1', 1), "\n";
echo max(NAN, 1), min(NAN, 1), max(1, NAN), min(1, NAN), max(1, NAN, 2), min(3, NAN, 2), "\n";
echo M_PI, ' ', pi(), ' ', M_E, ' ', M_SQRT2, ' ', PHP_ROUND_HALF_EVEN, ' ', round(2.5, 0, PHP_ROUND_HALF_EVEN), round(-2.5, 0, PHP_ROUND_HALF_DOWN), round(3.5, 0, PHP_ROUND_HALF_ODD), "\n";
echo getrandmax(), ' ', mt_getrandmax(), "\n";
// Rows from a seed, with each function that takes from them.
show_row(1);
show_row(0);
show_row(-7);
show_row(4294967297);
function show_row($seed_number) {
    mt_srand($seed_number);
    for ($turn_index = 0; $turn_index < 700; $turn_index++) { $row_sum = mt_rand(); }
    echo $row_sum, ' ', mt_rand(), ' ', mt_rand(1, 6), ' ', rand(), ' ', rand(1, 6), ' ', rand(6, 1), ' ', mt_rand(0, PHP_INT_MAX), ' ', mt_rand(PHP_INT_MIN, PHP_INT_MAX), ' ';
    srand($seed_number);
    echo rand(1, 1000000), ' ', eval('return mt_rand(1, 1000000);'), ' ', call_user_func('rand', 1, 1000000), ' ', call_user_func('mt_rand'), "\n";
    mt_srand($seed_number, 1);
    echo mt_rand(1, 1000), ' ', rand(1, 1000), ' ', mt_rand(), "\n";
}
// The numbers of the unseeded functions, by what holds for each.
echo random_int(3, 3), ' ', random_int(1, 6) < 7, ' ', count_bytes(random_bytes(20)), ' ', lcg_value() < 1, ' ', lcg_value() > 0, "\n";
function count_bytes($checked_text) {
    $byte_count = 0;
    while (isset($checked_text[$byte_count])) { $byte_count++; }
    return $byte_count;
}
// `min` and `max` of two values read a variable once the other value is
// worked out, as operators do; the others copy it first.
function read_late($first_number) {
    echo min($first_number, $first_number = 5), ' ', max($first_number, $first_number++), ' ';
    echo max($first_number, 2.5), ' ', min($first_number, -7), ' ', min($first_number, ($first_number)), ' ';
    echo min($first_number, $first_number = 50, 70), ' ', pow($first_number, $first_number = 2), ' ';
    echo min($first_number, $first_number *= 10), ' ', call_user_func('min', $first_number, $first_number = 1), "\n";
}
read_late(1);
read_late(9);
echo min($unset_number, (float) $other_unset), ' ', max($unset_number, $other_unset + 1), ' ', max($unset_number, $other_unset), "\n";
$late_number = 1;
echo min($late_number, $late_number = 5), ' ', max($late_number, $late_number++), ' ', eval('return min($late_number, $late_number = 3);'), "\n";
