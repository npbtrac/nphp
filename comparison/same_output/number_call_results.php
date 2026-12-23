<?php
// Functions on numbers (epic 20, story 6) called with many values, in the
// forms compiled programs have code of their own for: whole numbers,
// floats, 0, values below 0, NAN and INF. The digit strings go over the
// string their target holds, longer and shorter, also when something else
// uses it still.
function show_digits($whole_number) {
    $shown_digits = dechex($whole_number);
    $kept_digits = $shown_digits;
    $shown_digits = dechex($whole_number * 7919);
    $shown_digits = decbin($whole_number * 104729);
    $shown_digits = decoct($whole_number * 12345678901);
    echo $kept_digits, ' ', $shown_digits, ' ', decbin($whole_number), ' ';
    echo base_convert($kept_digits, 16, 2), ' ', base_convert($shown_digits, 8, 16), ' ';
    echo bindec(decbin($whole_number)), ' ', octdec($shown_digits), "\n";
    $shown_digits = base_convert($shown_digits, 8, 16);
    $shown_digits = base_convert($shown_digits, 16, 36);
    echo $shown_digits, "\n";
}
function show_floats($whole_number) {
    $small_float = $whole_number / 7;
    $large_float = $whole_number * 1.5;
    echo floor($small_float), ' ', ceil($small_float), ' ', round($small_float), ' ', round($large_float), "\n";
    echo abs($small_float), ' ', abs($whole_number), ' ', sqrt(abs($whole_number)), "\n";
    echo exp($small_float), ' ', log(abs($small_float) + 1), ' ', log10($whole_number + 4), "\n";
    echo hypot($small_float, $large_float), ' ', fmod($large_float, 3), ' ', pow(2, $small_float), "\n";
    echo pow($whole_number, 2), ' ', pow(0, 1.5), ' ', fdiv($whole_number, 0), ' ', fdiv(0, $whole_number), "\n";
    echo is_nan(fdiv($whole_number, 0)) ? 'nan' : 'number', ' ';
    echo is_infinite(fdiv($whole_number, 0)) ? 'infinite' : 'not infinite', ' ';
    echo is_finite($small_float) ? 'finite' : 'not finite', "\n";
}
function show_wholes($whole_number) {
    echo min($whole_number, 5), ' ', max($whole_number, 5), ' ', min($whole_number / 7, 2), ' ', max(2, $whole_number / 7), "\n";
    echo intdiv($whole_number, 3), ' ', intdiv(100, $whole_number ?: 1), "\n";
}
for ($turn_index = -3; $turn_index < 70; $turn_index++) {
    show_digits($turn_index);
    show_floats($turn_index);
    show_wholes($turn_index);
}
$smallest_number = PHP_INT_MIN;
echo abs($smallest_number), ' ', abs('-5'), ' ', abs(-0.0), ' ', round(-0.4), ' ', abs(true), ' ', floor(true), "\n";
echo dechex($smallest_number), ' ', decoct(-1), ' ', bindec(str_or_same('102')), "\n";
function str_or_same($given_text) {
    return $given_text;
}
// `mt_rand` with written limits, before and after a seed.
echo mt_rand(5, 5), ' ', mt_rand(0, 0), "\n";
mt_srand(3);
echo mt_rand(1, 10), ' ', mt_rand(0, 4294967295), ' ', mt_rand(2, 9223372036854775807), ' ', rand(1, 10), "\n";
mt_srand(3, 1);
echo mt_rand(1, 10), ' ', rand(1, 10), "\n";
// The generator renews its numbers after 624 of them.
$number_total = 0;
for ($turn_index = 0; $turn_index < 3000; $turn_index++) {
    $number_total = ($number_total * 31 + mt_rand(0, 1000000)) % 1000000007;
}
echo $number_total, "\n";
mt_srand(20261224);
for ($turn_index = 0; $turn_index < 3000; $turn_index++) {
    $number_total = ($number_total * 31 + mt_rand(0, 1000000)) % 1000000007;
}
echo $number_total, "\n";
echo intdiv($smallest_number, -1);
