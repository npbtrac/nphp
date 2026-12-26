<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// functions that read and change the script's own variables, reached with
// `global`. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$added_total = 0;
$added_check = 0;
$added_count = 0;
$scale_factor = rand(2, 9);
$scaled_total = 0;
$scaled_check = 0;
$label_text = '';
$label_total = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $added_number = rand(1, 1000);
    add_number($added_number);
    $added_check += $added_number;
    $scaled_total += scale_number($added_number);
    $scaled_check += $added_number * $scale_factor;
    set_label($added_number);
    $label_total += $label_text === 'n' . $added_number;
}

function add_number($added_number) {
    global $added_total, $added_count;
    $added_total += $added_number;
    $added_count++;
}
function scale_number(int $given_number): int {
    global $scale_factor;
    return $given_number * $scale_factor;
}
function set_label($label_number) {
    global $label_text;
    $label_text = 'n' . $label_number;
}
echo $added_total, ' ', $added_check, "\n";
echo $added_count, ' ', $turn_index, "\n";
echo $scaled_total, ' ', $scaled_check, "\n";
echo $label_total, ' ', $turn_index, "\n";
echo $turn_count, ' ', $turn_index, "\n";
