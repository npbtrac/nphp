<?php
// column-values.php with its arrays given to a function of the script,
// so each of them is really made. In a loop of 1,000,000 turns:
// array_column of 20 rows, with a key for each value and without. The numbers
// are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$row_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $row_items[] = ['id' => 'r' . $item_index, 'size' => rand(1, 1000), 'name' => 'n' . rand(1, 1000)];
}
$column_total = 0;
$column_check = 0;
$turn_count = 0;
$kept_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $row_number = rand(0, 19);
    $new_size = rand(1, 1000);
    $row_items[$row_number]['size'] = $new_size;
    $size_list = array_column($row_items, 'size');
    $column_total += $size_list[$row_number] + count($size_list);
    $size_items = array_column($row_items, 'size', 'id');
    $column_total += $size_items['r' . $row_number];
    $column_check += 2 * $new_size + 20;
    $kept_count += keep_arrays($size_list, $size_items);
}
echo $column_total, ' ', $column_check, "\n";
echo $kept_count, ' ';
echo $turn_count, ' ', $turn_index, "\n";

function keep_arrays($given_one, $given_two) {
    return count($given_one) + count($given_two);
}
