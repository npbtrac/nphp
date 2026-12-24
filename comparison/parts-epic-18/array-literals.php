<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// arrays written in the script, with values worked out. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $first_number = rand(1, 1000);
    $second_number = rand(1, 1000);
    $number_pair = [$first_number, $second_number];
    $number_map = ['first' => $first_number, 'second' => $second_number, 7 => 1,];
    $old_form = array($second_number, 'name' => 'n' . $first_number);
    $label_total += $number_pair[0] + $number_map['second'] + $number_map[7] + $old_form[0];
    $label_check += $first_number + 2 * $second_number + 1;
    $label_total += $old_form['name'] === 'n' . $first_number;
    $label_check++;
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
