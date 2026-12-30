<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_merge_recursive and array_replace_recursive of the settings of
// a program and what a user chose. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$setting_items = [
    'size' => ['width' => 10, 'height' => 20],
    'names' => ['first', 'second'],
    'level' => 3,
    'colors' => ['text' => 'black', 'page' => 'white'],
];
$deep_total = 0;
$deep_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $new_number = rand(1, 1000);
    $chosen_items = ['size' => ['height' => $new_number], 'names' => ['n' . $new_number], 'level' => $new_number];
    $replaced_items = array_replace_recursive($setting_items, $chosen_items);
    $deep_total += $replaced_items['size']['height'] + $replaced_items['size']['width'];
    $deep_total += $replaced_items['level'] + count($replaced_items['names']);
    $deep_check += 2 * $new_number + 12;
    $merged_items = array_merge_recursive($setting_items, $chosen_items);
    $deep_total += $merged_items['size']['height'][1] + $merged_items['level'][1];
    $deep_total += count($merged_items['names']);
    $deep_check += 2 * $new_number + 3;
}
echo $deep_total, ' ', $deep_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
