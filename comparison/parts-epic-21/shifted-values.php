<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_shift and array_unshift of a short list, a queue and an array
// with keys. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $number_list[] = rand(1, 1000);
}

$name_items = ['first' => 1, 'second' => 2, 'third' => 3];
$queue_list = [1, 2, 3, 4, 5];
$shift_total = 0;
$shift_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $new_number = rand(1, 1000);
    $shift_total += array_unshift($number_list, $new_number, $turn_index);
    $shift_total += array_shift($number_list) + array_shift($number_list);
    $shift_check += 22 + $new_number + $turn_index;
    $queue_list[] = $new_number;
    $shift_total += array_shift($queue_list) > 0 ? 1 : 0;
    $shift_total += count($queue_list);
    $shift_check += 6;
    array_unshift($name_items, $new_number);
    $shift_total += array_shift($name_items) + $name_items['second'];
    $shift_check += $new_number + 2;
}
echo $shift_total, ' ', $shift_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
