<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns: an
// array given to a function, which gives back a changed copy, while the
// caller's stays as it was. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$copy_total = 0;
$copy_check = 0;
$turn_count = 0;
$kept_list = [1, 2, 3, 4, 5, 6, 7, 8];
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 7);
    $new_number = rand(1, 1000);
    $changed_list = change_copy($kept_list, $place_number, $new_number);
    $copy_total += $changed_list[$place_number] + $kept_list[$place_number] + count($changed_list);
    $copy_total += $changed_list == $kept_list ? 1 : 0;
    $copy_check += $new_number + $place_number + 9 + ($new_number == $place_number + 1);
}
echo $copy_total, ' ', $copy_check, "\n";
echo add_items($kept_list), " 36\n";
echo $turn_count, ' ', $turn_index, "\n";

function change_copy($given_list, $place_number, $new_number) {
    $given_list[$place_number] = $new_number;
    return $given_list;
}
function add_items($number_list) {
    $number_total = 0;
    for ($item_index = 0; $item_index < count($number_list); $item_index++) {
        $number_total += $number_list[$item_index];
    }
    return $number_total;
}
