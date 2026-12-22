<?php
// Loops of whole numbers with every kind of step they are made of, each
// also with the values such a step can't take: floats, strings, true,
// null, no value, and numbers past 64 bits. return from inside if, while
// and for, in every nesting.

function find_in_loop($search_value) {
    for ($loop_index = 0; $loop_index < 10; $loop_index++) {
        $while_index = 0;
        while ($while_index < 2) {
            if ($loop_index == $search_value) {
                return $loop_index * 10 + $while_index;
            }
            $while_index++;
        }
    }
    return -1;
}
function pick_branch($search_number) {
    if ($search_number % 3 == 0) {
        return 0;
    } elseif ($search_number % 3 == 1) {
        return 1;
    }
    return 2;
}
function pick_other($search_number) {
    if ($search_number % 300 != 299) {
        if ($search_number % 256 == 255) {
            return 'small';
        }
        return 'other';
    }
    return 'large';
}
function leave_while($limit_value) {
    $step_count = 0;
    while (true) {
        $step_count++;
        if ($step_count >= $limit_value) {
            return $step_count;
        }
        if ($step_count > 50) {
            return 'stopped';
        }
    }
}

$found_total = 0;
$branch_total = 0;
for ($turn_index = -12; $turn_index < 700; $turn_index++) {
    $found_total = $found_total + find_in_loop($turn_index) + pick_branch($turn_index);
    $branch_total = $branch_total + $turn_index + $turn_index % 3;
}
echo $found_total, ' ', $branch_total, "\n";
for ($turn_index = 254; $turn_index < 600; $turn_index = $turn_index + 45) {
    echo pick_other($turn_index), ' ', pick_other($turn_index + 1), ' ';
}
echo pick_other(255), ' ', pick_other(299), ' ', pick_other(-299), "\n";
echo find_in_loop(3.0), ' ', find_in_loop('4'), ' ', find_in_loop(true), ' ', find_in_loop(null), ' ';
echo find_in_loop('x'), ' ', find_in_loop(2.5), ' ', leave_while(7), ' ', leave_while(7.5), ' ', leave_while('60'), "\n";
echo pick_branch(4.0), ' ', pick_branch('5'), ' ', pick_branch(true), ' ', pick_branch(-4), ' ', pick_branch(4294967297), "\n";

// Each operator, with one value that changes its type on the way.
function run_steps($first_value, $second_value) {
    $sum_value = 0;
    for ($loop_index = 1; $loop_index < 6; $loop_index++) {
        $sum_value = $first_value + $second_value;
        $difference_value = $first_value - $second_value;
        $product_value = $first_value * $second_value;
        $quotient_value = $first_value / $second_value;
        $added_value = $first_value + 5;
        $taken_value = $first_value - 7;
        $scaled_value = $first_value * 3;
        $halved_value = $first_value / 2;
        $third_value = $first_value / 3;
        $chained_value = $sum_value + $difference_value + $product_value + $added_value;
        $twice_value = $first_value + 27 - 9;
        $is_below = $first_value < $second_value;
        $is_same = $first_value == $second_value;
        $is_most = $first_value >= $second_value;
        $first_value++;
        $second_value--;
        if ($second_value == 0) {
            $second_value = 11;
        }
        echo $sum_value, ' ', $difference_value, ' ', $product_value, ' ', $quotient_value, ' ', $added_value, ' ';
        echo $taken_value, ' ', $scaled_value, ' ', $halved_value, ' ', $third_value, ' ', $chained_value, ' ';
        echo $twice_value, ' ', $is_below ? 'below' : 'not', ' ', $is_same ? 'same' : 'not', ' ', $is_most ? 'most' : 'not', "\n";
    }
}
run_steps(17, 4);
run_steps(-17, 4);
run_steps(2.5, 4);
run_steps(8, -0.5);
run_steps('12', 5);
run_steps(9223372036854775800, 3);
run_steps(-9223372036854775807, -1);
run_steps(4294967295, 65536);

// Whole numbers alone: the operators that take nothing else.
$whole_total = 0;
for ($left_number = -40; $left_number < 40; $left_number++) {
    $right_number = $left_number + 41;
    $whole_total = $whole_total + $left_number % $right_number;
    $whole_total = $whole_total + ($left_number & 12);
    $whole_total = $whole_total + ($left_number | 3);
    $whole_total = $whole_total + ($left_number ^ $right_number);
    $whole_total = $whole_total + ($right_number << 2);
    $whole_total = $whole_total + ($left_number >> 1);
    $whole_total = $whole_total + $left_number % 7;
    $whole_total = $whole_total + $left_number % 8;
}
echo $whole_total, "\n";

// Every comparison, on both sides of equal, with a number and a variable.
for ($limit_value = 4; $limit_value < 7; $limit_value++) {
    $below_count = 0; $most_count = 0; $above_count = 0; $least_count = 0; $same_count = 0; $other_count = 0;
    for ($loop_index = 0; $loop_index < 10; $loop_index++) {
        if ($loop_index < $limit_value) { $below_count++; }
        if ($loop_index <= $limit_value) { $most_count++; } else { $most_count += 100; }
        if ($loop_index > $limit_value) { $above_count++; } else { $above_count += 100; }
        if ($loop_index >= $limit_value) { $least_count++; }
        if ($loop_index == $limit_value) { $same_count++; } else { $same_count += 100; }
        if ($loop_index != $limit_value) { $other_count++; }
        if ($loop_index <= 5) { $below_count += 1000; }
        if ($loop_index > 5) { $above_count += 1000; } else { $above_count += 10000; }
        if ($loop_index !== 5) { $other_count += 1000; }
    }
    echo $below_count, ' ', $most_count, ' ', $above_count, ' ', $least_count, ' ', $same_count, ' ', $other_count, "\n";
}

// A loop whose variables hold something else at first, or nothing yet.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $late_value = $turn_index == 2 ? 1.5 : $turn_index;
    $text_value = 'text';
    $text_value = 5;
    $copied_value = $late_value;
    $moved_value = $copied_value;
    $missing_sum = $turn_index + $never_set;
    $late_value++;
    $moved_value--;
    echo $late_value, ' ', $moved_value, ' ', $text_value, ' ', $missing_sum, "\n";
}

// A limit that moves, and one that isn't a whole number.
$moving_limit = 5;
for ($loop_index = 0; $loop_index < $moving_limit; $loop_index++) {
    if ($loop_index == 3) {
        $moving_limit = 7.5;
    }
    $last_index = $loop_index;
}
echo $loop_index, ' ', $last_index, "\n";
// A loop's number that goes past 64 bits becomes a float.
$turn_count = 0;
for ($loop_index = 9223372036854775804; $loop_index > 5; $loop_index++) {
    $last_index = $loop_index;
    $turn_count++;
    if ($turn_count > 6) {
        break;
    }
}
echo $loop_index, ' ', $last_index, ' ', $turn_count, "\n";

// The string and true written in the script, by echo.
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    echo 'one', ' ', "two\n", '', true, false, null, 7, ' ', 1.5, "\n";
    ?>text outside
<?php
}
// '<text>' . $number again and again, into a string that is used
// elsewhere too, or not, or longer or shorter than the last; and values
// a call gives past its function's parameters.
function keep_first($first_value, $second_value) {
    return $first_value;
}
$kept_label = '';
$label_total = 0;
for ($turn_index = -3; $turn_index < 12; $turn_index++) {
    $big_number = $turn_index * 1111111111111;
    $number_label = 'n' . $big_number;
    $long_label = 'a text of more than thirty bytes: ' . $turn_index;
    if ($turn_index % 4 == 0) {
        $kept_label = $number_label;
    }
    $label_total = $label_total + keep_first($turn_index, $turn_index + 1, $number_label, $long_label, $kept_label);
    $number_label = 'm' . $turn_index;
    echo $number_label, ' ', $kept_label, ' ', $long_label, "\n";
}
echo $label_total, ' ', keep_first($number_label, 1, $number_label = 'changed', $number_label), ' ', $number_label, "\n";
function find_rest($left_number, $right_number) {
    return $left_number % $right_number;
}
// Steps the loop of numbers has done by functions outside it: strings
// joined and compared, null, !, two comparisons in one if; with values of
// every type, and variables with no value, whose warnings come each turn.
$mixed_total = 0;
$mixed_count = 0;
for ($turn_index = -2; $turn_index < 13; $turn_index++) {
    $first_number = $turn_index + 3;
    $second_number = $first_number * 2;
    $third_number = $second_number - $turn_index;
    $mixed_total = $mixed_total + $third_number;
    $mixed_total = $mixed_total - $first_number;
    $number_label = 'v' . $turn_index;
    if ('0' . $turn_index == '03') { $mixed_count = $mixed_count + 1; }
    if ('0' . $turn_index === '03') { $mixed_count = $mixed_count + 10; }
    if ('1' . $turn_index < '15') { $mixed_count = $mixed_count + 100; }
    if ($number_label === 'v7') { $mixed_count = $mixed_count + 1000; }
    if ($number_label > 'v3') { $mixed_count = $mixed_count + 10000; }
    $other_value = $turn_index % 5;
    if ($other_value == 0) { $other_value = null; }
    if ($other_value == 1) { $other_value = 1.5; }
    if ($other_value == 2) { $other_value = 'v7'; }
    if ($other_value == 3) { $other_value = true; }
    if ($other_value === null) { $mixed_count = $mixed_count + 100000; }
    if ($other_value == $first_number) { $mixed_count = $mixed_count + 1000000; }
    if ($other_value === $number_label) { $mixed_count = $mixed_count + 10000000; }
    if ($other_value < $first_number && $number_label != 'v5') { $mixed_count = $mixed_count + 100000000; }
    if ($other_value > $first_number || $other_value == 'v7') { $mixed_count = $mixed_count + 1000000000; }
    $mixed_total = $mixed_total + !($other_value == $first_number) + ($turn_index > 4) + ($other_value != $first_number);
    if ($turn_index > 10 && $never_given == $first_number) { $mixed_total = $mixed_total + 7; }
    if ($turn_index > 11 || $never_given === null) { $mixed_total = $mixed_total + 11; }
    $mixed_total = $mixed_total + ($never_given < $turn_index);
}
echo $mixed_total, ' ', $mixed_count, "\n";
// The same, back to an earlier step until a string is the right one.
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $inner_number = 0;
    do {
        $inner_number = $inner_number + 1;
        $mixed_total = $mixed_total + $inner_number;
        $mixed_total = $mixed_total - $turn_index;
        $inner_label = 'w' . $inner_number;
    } while ($inner_label !== 'w12');
    $mixed_total = $mixed_total + $inner_number;
}
echo $mixed_total, ' ', $inner_label, "\n";
// Whole numbers of every length, printed and joined.
$length_number = 1;
for ($turn_index = 0; $turn_index < 19; $turn_index++) {
    echo $length_number - 1, ' ', $length_number, ' ', -$length_number, ' ', 1 - $length_number, ' ', 'n' . ($length_number + 1), "\n";
    if ($turn_index < 18) { $length_number = $length_number * 10; }
}
echo 9223372036854775807, ' ', -9223372036854775807 - 1, ' ', 10203040506070809, ' ', 1000200030004, "\n";

// An error in the middle of a loop's turn: what ran before it stays.
for ($turn_index = 3; $turn_index > -1; $turn_index--) {
    $whole_total = $whole_total + 1;
    $left_value = find_rest(10, $turn_index, $number_label, $turn_index);
    echo $left_value, ' ';
}
