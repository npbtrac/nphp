<?php
// One part of script-epic-18.php alone, in 1,000,000 turns: in each, a
// foreach over the keys and values of a small array with names for keys.
// The numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$value_total = 0;
$value_check = 0;
$name_total = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $user_number = rand(1, 1000);
    $user_age = rand(1, 99);
    $user_items = ['id' => $user_number, 'age' => $user_age, 'role' => 'editor', 9 => 1];
    foreach ($user_items as $item_name => $item_value) {
        if ($item_name === 'role') {
            $name_total += $item_value === 'editor';
            continue;
        }
        $value_total += $item_value;
    }
    $value_check += $user_number + $user_age + 1;
}
echo $value_total, ' ', $value_check, "\n";
echo $name_total, ' ', $turn_count, "\n";
echo $turn_count, ' ', $turn_index, "\n";
