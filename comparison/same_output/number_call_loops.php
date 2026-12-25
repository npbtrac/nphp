<?php
// Functions on numbers in loops long enough for interpreter mode's loop of
// numbers, where each function has a routine of its own: with values of
// every kind that change from turn to turn, values written in the script
// of every size, and values worked out right before the call (epic 20,
// story 6).
function pick_value($value_index) {
    return match ($value_index % 18) {
        0 => 0,
        1 => 1,
        2 => -7,
        3 => 2.5,
        4 => -2.5,
        5 => 10,
        6 => 0.1,
        7 => -0.0,
        8 => 1e300,
        9 => INF,
        10 => NAN,
        11 => PHP_INT_MAX,
        12 => PHP_INT_MIN,
        13 => 16383,
        14 => 16384,
        15 => 0.285,
        16 => 1e-310,
        17 => 63,
    };
}

// One value, of a kind that changes: whole numbers and floats in one slot.
$shown_text = '';
for ($turn_index = 0; $turn_index < 72; $turn_index++) {
    $first_value = pick_value($turn_index);
    $shown_text .= $turn_index . ':';
    $given_value = floor($first_value); $shown_text .= ' ' . $given_value;
    $given_value = ceil($first_value); $shown_text .= ' ' . $given_value;
    $given_value = round($first_value); $shown_text .= ' ' . $given_value;
    $given_value = round($first_value, 2); $shown_text .= ' ' . $given_value;
    $given_value = round($first_value, -1); $shown_text .= ' ' . $given_value;
    $given_value = sqrt($first_value); $shown_text .= ' ' . $given_value;
    $given_value = exp($first_value); $shown_text .= ' ' . $given_value;
    $given_value = log($first_value); $shown_text .= ' ' . $given_value;
    $given_value = log10($first_value); $shown_text .= ' ' . $given_value;
    $given_value = deg2rad($first_value); $shown_text .= ' ' . $given_value;
    $given_value = rad2deg($first_value); $shown_text .= ' ' . $given_value;
    $given_value = abs($first_value); $shown_text .= ' ' . $given_value;
    if (is_nan($first_value)) { $shown_text .= ' nan'; }
    if (is_finite($first_value)) { $shown_text .= ' finite'; }
    if (is_infinite($first_value)) { $shown_text .= ' infinite'; }
    $shown_text .= "\n";
}
echo $shown_text;

// Two values, in variables, written in the script, and worked out.
for ($first_index = 0; $first_index < 18; $first_index++) {
    $first_value = pick_value($first_index);
    $shown_text = $first_index . ':';
    for ($second_index = 0; $second_index < 18; $second_index++) {
        $second_value = pick_value($second_index);
        $shown_text .= ' ' . max($first_value, $second_value) . ' ' . min($first_value, $second_value);
        $shown_text .= ' ' . max($first_value, 16383, $second_value) . ' ' . min(-16384, $first_value, $second_value);
        $shown_text .= ' ' . max($first_value, 16384) . ' ' . min($first_value, -16385) . ' ' . min(0.5, $second_value);
        $shown_text .= ' ' . fmod($first_value, $second_value) . ' ' . fdiv($first_value, $second_value);
        $shown_text .= ' ' . hypot($first_value, $second_value) . ' ' . hypot($first_value, 3);
        $shown_text .= ' ' . fpow($first_value, $second_value) . ' ' . fmod($first_value * 7.5, 7.5);
        if ($first_value != 0) { $shown_text .= ' ' . pow($first_value, $second_value) . ' ' . pow(10, $second_value); }
    }
    echo $shown_text, "\n";
}

// Whole numbers only, with powers that fit no whole number, and halves.
$whole_total = 0;
$float_total = 0;
for ($turn_index = -300; $turn_index < 300; $turn_index++) {
    $whole_total += intdiv($turn_index * 1000003, 7) + intdiv($turn_index, 300 + $turn_index % 2) + abs($turn_index);
    $float_total += $turn_index / 2 + $turn_index / 10 + min($turn_index / 2, 3) + max($turn_index / 5, $turn_index / 4);
    $whole_total ^= max($turn_index, 5, $turn_index * $turn_index) - min($turn_index, 5, 100000);
    $float_total += pow($turn_index, 3) + pow($turn_index, 2) / 7;
}
echo $whole_total, ' ', $float_total, "\n";
for ($turn_index = 0; $turn_index < 70; $turn_index++) {
    echo pow(2, $turn_index), ' ', pow(-3, $turn_index), ' ', pow(10, $turn_index), ' ', pow(2, -$turn_index), "\n";
}

// Strings of digits, read and written.
$digit_total = 0;
$digit_text = '';
for ($turn_index = -40; $turn_index < 400; $turn_index++) {
    $base_number = $turn_index * 40503;
    $hex_text = dechex($base_number);
    $bit_text = decbin($base_number);
    if ($turn_index >= 0) {
        $digit_total += hexdec($hex_text) + bindec($bit_text) + octdec(decoct($base_number));
        $digit_text = base_convert($hex_text, 16, 36) . base_convert(dechex($base_number), 16, 7);
    }
    if ($turn_index % 37 == 0) { echo $hex_text, ' ', $bit_text, ' ', decoct($base_number), ' ', $digit_text, "\n"; }
}
echo $digit_total, "\n";

// Values the quick rules don't know, in the middle of a loop: a string, a
// boolean and one that goes from a number to a string.
$changing_value = 0;
$turn_total = 0;
for ($turn_index = 0; $turn_index < 200; $turn_index++) {
    $changing_value = $turn_index % 50 == 49 ? '12.5' : ($turn_index % 50 == 48 ? true : $turn_index);
    $turn_total += floor($changing_value) + max($changing_value, 7) + abs($changing_value) + sqrt($changing_value) + round($changing_value, 1);
    $turn_total += fmod($changing_value, 7) + hypot($changing_value, 2);
}
echo $turn_total, "\n";

// A seed's row in a loop, with ranges of every kind.
mt_srand(42);
$row_text = '';
$row_total = 0;
for ($turn_index = 0; $turn_index < 2000; $turn_index++) {
    $row_total += mt_rand(1, 100) + rand(1, 6) + mt_rand(0, 255) + mt_rand(-5, 3000000000) + mt_rand(0, 4294967295);
    $row_total ^= mt_rand(1, 4000000000) + mt_rand(5, 5) + rand(-100000, 100000);
    $row_total ^= mt_rand(PHP_INT_MIN, PHP_INT_MAX) ^ mt_rand(0, 9000000000000000000);
    if ($turn_index % 100 == 0) { $row_text .= ' ' . $row_total; }
}
echo $row_text, "\n";

// No seed: the numbers stay in their range.
mt_srand();
$outside_count = 0;
for ($turn_index = 0; $turn_index < 2000; $turn_index++) {
    $picked_number = mt_rand(-3, 3);
    if ($picked_number < -3 || $picked_number > 3) { $outside_count++; }
}
echo $outside_count, "\n";
