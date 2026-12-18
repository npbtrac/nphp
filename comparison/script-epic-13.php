<?php
// Everything epic 13 built, in a loop of 1,000,000 turns: floats,
// strings, true, false and null, the operators, if, while and comments.
// Every value comes from rand(), so no turn can use what another worked
// out. Totals that must be the same are counted in two ways and printed
// in pairs. Floats are eighths, so their sums are exact in any order.
$whole_total = 0;
$whole_check = 0;
$float_total = 0.5;
$float_check = 0.5;
$text_same = 0;
$text_check = 0;
$numeric_total = 0.5;
$numeric_check = 0.5;
$compare_count = 0;
$compare_check = 0;
$branch_count = 0;
$branch_check = 0;
$while_total = 0;
$while_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    # Whole numbers: -, *, /, %, - before a value, --.
    $left_number = rand(-1000000, 1000000);
    $right_number = rand(1, 1000);
    $difference = $left_number - $right_number;
    $product = $left_number * $right_number;
    $exact_quotient = $product / $right_number;
    $remainder = $left_number % $right_number;
    $negated = -$left_number;
    $counted_down = $right_number;
    $counted_down--;
    $counted_down--;
    $whole_total = $whole_total + $difference + $exact_quotient + $remainder + $negated + $counted_down;
    $whole_check = $whole_check + $left_number - $right_number + $remainder + $right_number - 2;

    /* Floats: written, from /, mixed with whole numbers, -- and ++,
       and a whole number too large for 64 bits. */
    $eighths = rand(-8000, 8000) / 8;
    $float_sum = $eighths + 0.25 + rand(0, 100);
    $float_product = $eighths * 2.0;
    $float_difference = 1.5 - $eighths;
    $stepped_float = $eighths;
    $stepped_float++;
    $stepped_float--;
    $stepped_float--;
    $float_total = $float_total + $float_sum + $float_product + $float_difference + $stepped_float;
    $float_check = $float_check + $eighths * 3 + 0.25 + ($float_sum - $eighths - 0.25) + 1.5 - 1;
    $too_large = 9223372036854775807 + rand(1, 9);
    $large_float = 1e18 * rand(1, 9);

    // Strings: single and double quotes, escapes, . with every type.
    $number_text = 'n' . rand(0, 999);
    $float_text = $eighths . "\t";
    $mixed_text = $number_text . '-' . $left_number . ':' . true . false . null . "\n";
    $quoted_text = 'it\'s \\ ' . "say \"$\" now";
    $joined_text = $mixed_text . $quoted_text . $too_large . ' ' . $large_float;
    if ($mixed_text === $number_text . '-' . $left_number . ":1\n") { $text_same++; }
    if ($quoted_text == "it's \\ say \"\$\" now") { $text_same++; }
    if ($joined_text != $mixed_text . $quoted_text) { $text_same++; }
    $text_check = $text_check + 3;

    // Strings that are numbers, and true, false and null as numbers.
    $numeric_text = '' . rand(0, 1000);
    $numeric_sum = $numeric_text + 1 + ' 2.5' + true + false + null;
    $numeric_total = $numeric_total + $numeric_sum;
    $numeric_check = $numeric_check + $numeric_text + 4.5;

    // Comparisons on every pair of types, and !, && and ||.
    $first_value = rand(0, 20);
    $second_value = rand(0, 20) . '';
    $third_value = rand(0, 20) / 2;
    if ($first_value == $second_value) { $compare_count++; }
    if ($first_value != $second_value) { $compare_count++; }
    if ($first_value === $first_value + 0) { $compare_count++; }
    if ($third_value !== $first_value) { $compare_count++; }
    if ($first_value <= $third_value && $second_value >= 'a') { $compare_count++; }
    if ($first_value > $third_value || $second_value < '10') { $compare_count++; }
    if (!($first_value == $second_value) && !null) { $compare_count++; }
    $compare_check = $compare_check + 2 + ($first_value != $third_value) + ($third_value < $first_value || $second_value + 0 < 10) + !($first_value == $second_value);

    // if, elseif, else if and else; any value as a condition.
    $branch_value = rand(0, 5);
    if ($branch_value == 0) {
        $branch_count = $branch_count + 1;
    } elseif ($branch_value == 1) {
        $branch_count = $branch_count + 2;
    } else if ('0' . $branch_value == '02') {
        $branch_count = $branch_count + 3;
    } else {
        $branch_count = $branch_count + 4;
    }
    $branch_check = $branch_check + $branch_value + 1 - ($branch_value > 3) * ($branch_value - 3);
    if ($branch_value % 2) { $branch_count++; $branch_check++; }
    if ('') { $branch_count = $branch_count + 1000; }
    if (0.0 || '0' || null || false) { $branch_count = $branch_count + 1000; }

    // while: random length, one that never runs, one counting down.
    $while_index = rand(0, 6);
    $while_end = rand(0, 6);
    $while_check = $while_check + ($while_end - $while_index) * ($while_end > $while_index);
    while ($while_index < $while_end) {
        $while_total++;
        $while_index++;
    }
    $while_down = rand(1, 4);
    $while_check = $while_check + $while_down;
    while ($while_down > 0) {
        $while_total++;
        $while_down--;
    }
    while (false) {
        $while_total = $while_total + 1000;
    }

    $turn_count++;
    // echo with several values.
    echo $number_text, ' ', $eighths, ' ', $product, ' ', $too_large, "\n";
}
?>

totals
<?php
echo $whole_total, ' ', $whole_check, "\n";
echo $float_total, ' ', $float_check, "\n";
echo $text_same, ' ', $text_check, "\n";
echo $numeric_total, ' ', $numeric_check, "\n";
echo $compare_count, ' ', $compare_check, "\n";
echo $branch_count, ' ', $branch_check, "\n";
echo $while_total, ' ', $while_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
