<?php

// PHP's functions on numbers with values given by name, in loops and in
// functions whose defaults use them (epic 19 and epic 20 together).

function round_price($price, $places = 2, $least = null)
{
    $rounded = round(num: $price, precision: $places);

    return $rounded . '/' . ($least ?? floor($price / 2)) . "\n";
}

function find_share($part, $whole = 7, $share = 21 / 7)
{
    return floor(num: $part / $whole) + $share;
}

$given_total = 0;
$round_name = 'round';
for ($turn = 1; $turn <= 40; $turn++) {
    $given_total += intdiv(num2: 3, num1: $turn * 10);
    $given_total += abs(num: -$turn) + pow(exponent: 2, num: $turn);
    $given_total += max(1, $turn) - min($turn, 5);
    if ($turn % 8 === 0) {
        echo round(num: $turn / 3, precision: 2), ' ', round($turn / 3, precision: 1), ' ';
        echo $round_name(num: $turn * 1234.5, precision: -2), ' ';
        echo call_user_func('round', $turn / 7, precision: 3), ' ';
        echo fmod(num2: 3.5, num1: $turn), ' ', hypot(x: $turn, y: 3), ' ';
        echo log(num: $turn, base: 2), ' ', dechex(num: $turn * 99), ' ';
        echo base_convert(num: "$turn", to_base: 2, from_base: 10), ' ', $given_total, "\n";
        echo round_price(price: $turn / 9), round_price($turn / 9, least: 1.5), round_price(places: 0, price: $turn * 2.5);
        echo find_share(part: $turn * 3), ' ', find_share($turn, share: ceil(num: $turn / 16)), ' ', find_share(part: 9, whole: 2), "\n";
    }
}

function change_value($some_number, $step_number = 2)
{
    $some_number = $some_number * $step_number;

    return $some_number % ($step_number - 4);
}

for ($turn = 0; $turn < 3; $turn++) {
    // Copied bodies, whose products always fit.
    echo call_user_func('change_value', some_number: 7), ' ', call_user_func('change_value', some_number: $turn + 3), "\n";
}
mt_srand(seed: 42);
echo mt_rand(max: 100, min: 1), ' ', mt_rand(min: 1, max: 100), ' ', mt_rand(), ' ', rand(max: 9, min: 3), "\n";
srand(seed: 7);
echo mt_rand(max: 1000, min: 1), ' ', call_user_func('mt_rand', max: 1000, min: 1), "\n";
echo random_int(max: 4, min: 4), ' ', random_bytes(length: 12) === '' ? 'none' : 'bytes', "\n";
echo min(value: [3, 1, 2]), ' ', max(value: [3, 1, 2]), ' ', call_user_func('max', value: [4, 9]), "\n";
echo is_nan(num: sqrt(num: -1)) ? 'nan' : 'number', ' ', is_finite(num: 1.5) ? 'finite' : 'not', "\n";
echo eval('return round(precision: 1, num: 2.25) + intdiv(num1: 9, num2: 2);'), "\n";
echo lcg_value() < 1 ? "below 1\n" : "not below 1\n";
echo round(num: 5, precsion: 1);
