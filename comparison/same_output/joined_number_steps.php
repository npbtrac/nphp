<?php
// Steps on numbers that nphp runs two at a time: each pair here meets
// whole numbers, floats, the largest numbers, true, null and strings, so
// that both the quick way and every way out of it is taken.
$mixed_values = [
    0, 1, 1.0, -1, 7, 10, 100, -250, 2147483647, 4294967295, 4294967296,
    9007199254740992, 9007199254740993, -9007199254740993,
    PHP_INT_MAX, PHP_INT_MIN, 0.0, -0.0, 0.5, -2.5, 7.0, 1e15, 9007199254740992.0,
    9.2233720368547758e18, 1e300, INF, -INF, NAN, true, false, null, '12', '1.5', ' 3',
];

// A value and its kind: 1, 1.0 and true are not the same.
function show_kind($given_value)
{
    if ($given_value === true || $given_value === false) {
        return $given_value ? 'true' : 'false';
    }
    if ($given_value !== $given_value) {
        return 'NAN';
    }
    if ($given_value === (float) $given_value) {
        return 'f' . $given_value;
    }
    return $given_value === (int) $given_value ? 'i' . $given_value : "'" . $given_value . "'";
}

function write_two($first_value, $second_value)
{
    echo show_kind($first_value), ' ', show_kind($second_value), "\n";
}

function write_three($first_value, $second_value, $third_value)
{
    echo show_kind($first_value), ' ';
    write_two($second_value, $third_value);
}

// The smaller and the larger of two, chosen by a comparison, by min() and
// max(), and added to a total that is a whole number, then a float.
foreach ([0, 0.0, PHP_INT_MAX, '5'] as $first_total) {
    $chosen_total = $first_total;
    $extreme_total = $first_total;
    foreach ($mixed_values as $left_value) {
        foreach ($mixed_values as $right_value) {
            $chosen_total = $first_total;
            $chosen_total += $left_value < $right_value ? $left_value : $right_value;
            $extreme_total = $first_total;
            $extreme_total += min($left_value, $right_value);
            $extreme_total += max($left_value, $right_value, 3);
            echo show_kind($chosen_total), ' ', show_kind($extreme_total), ' ';
            echo show_kind(min($left_value, $right_value)), ' ';
            echo show_kind(max($left_value, $right_value)), "\n";
        }
    }
}

// Two products, then a call; a product and a sum added to a total.
foreach ($mixed_values as $left_value) {
    if ($left_value === ' 3') {
        continue;
    }
    $float_total = 0.5;
    $whole_total = 1;
    $length_value = hypot($left_value * 3, $left_value * 4);
    $float_total += $left_value * 2;
    $whole_total += $left_value * 2;
    write_three($length_value, $float_total, $whole_total);
    $first_product = $left_value * 3;
    $second_product = $first_product * 4;
    $first_product = $first_product * 5;
    $first_product = $first_product * 6;
    write_two($first_product, $second_product);
    $float_total += $left_value + 7;
    $float_total += $left_value + $second_product;
    $whole_total += $left_value + 7;
    $whole_total += $left_value * $second_product;
    write_two($float_total, $whole_total);
}

// A division whose target had a string or a list, by a power of two and by
// another number.
foreach ($mixed_values as $left_value) {
    foreach (['a text', [1, 2], null] as $old_value) {
        $even_share = $old_value;
        $even_share = $left_value / 8;
        $other_share = $old_value;
        $other_share = $left_value / 10;
        write_two($even_share, $other_share);
        $least_value = $old_value;
        $least_value = min($left_value, 12);
        $root_value = $old_value;
        $root_value = sqrt((float) $left_value);
        write_two($least_value, $root_value);
    }
}

// A call, then a test of what it gave, and a jump.
$test_counts = [0, 0, 0, 0];
foreach ($mixed_values as $left_value) {
    if ($left_value === null || $left_value === (string) $left_value) {
        continue;
    }
    foreach ([0, 1, -3, 0.0, 2.5, INF, NAN] as $right_value) {
        if (is_nan(fdiv($left_value, $right_value))) {
            $test_counts[0]++;
        }
        if (!is_nan(fdiv($left_value, $right_value)) && is_infinite(fdiv(-$left_value, $right_value))) {
            $test_counts[1]++;
        }
        if (is_finite(fdiv($left_value, $right_value))) {
            $test_counts[2]++;
        } else {
            $test_counts[3]++;
        }
        $is_wrong = is_nan(fmod($left_value, $right_value));
        echo show_kind($is_wrong), ' ';
    }
    echo "$test_counts[0],$test_counts[1],$test_counts[2],$test_counts[3]\n";
}

// Random numbers of a seed, one after the other, and after a step.
mt_srand(2026);
$step_count = 0;
$list_items = [];
for ($turn_index = 0; $turn_index < 50; $turn_index++) {
    $step_count++;
    $first_number = mt_rand(1, 100);
    $second_number = mt_rand(-50, 50);
    $third_number = mt_rand(0, 5000000000);
    $step_count++;
    $fourth_number = rand(1, 6);
    $list_items[] = $first_number + $second_number;
    echo $first_number, ' ', $second_number, ' ', $third_number, ' ', $fourth_number, "\n";
}
echo $step_count, "\n";
foreach ($list_items as $list_item) {
    echo $list_item, ' ';
}

// The step before the random number leaves the whole numbers.
$step_count = PHP_INT_MAX - 1;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $step_count++;
    $first_number = mt_rand(1, 1);
    $second_number = mt_rand(2, 2);
    write_three($step_count, $first_number, $second_number);
}
$text_count = 'Az';
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    @$text_count++;
    $first_number = mt_rand(1, 1);
    echo $text_count, $first_number, "\n";
}
