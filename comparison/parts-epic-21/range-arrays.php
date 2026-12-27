<?php
// number-ranges.php with its arrays given to a function of the script,
// so each of them is really made. In a loop of 1,000,000 turns:
// range of whole numbers, of floats and of letters. The numbers are in
// dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$range_total = 0;
$range_check = 0;
$turn_count = 0;
$kept_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $first_number = rand(1, 1000);
    $number_range = range($first_number, $first_number + 49);
    $range_total += $number_range[49] + count($number_range);
    $step_range = range($first_number + 40, $first_number, 10);
    $range_total += $step_range[4] + count($step_range);
    $float_range = range($first_number, $first_number + 2, 0.5);
    $range_total += $float_range[1];
    $letter_range = range('a', 'j');
    $range_total += $letter_range[$first_number % 10] === 'abcdefghij'[$first_number % 10] ? 1 : 0;
    $range_check += 3 * $first_number + 49 + 50 + 5 + 0.5 + 1;
    $kept_count += keep_arrays($number_range, $step_range, $float_range, $letter_range);
}
echo $range_total, ' ', $range_check, "\n";
echo $kept_count, ' ';
echo $turn_count, ' ', $turn_index, "\n";

function keep_arrays($given_one, $given_two, $given_three, $given_four) {
    return count($given_one) + count($given_two) + count($given_three) + count($given_four);
}
