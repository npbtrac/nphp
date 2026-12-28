<?php
// Reading an element of a variable used with `&` lets go of the array
// again: the next change of it copies nothing, and the read gives the same.
function pick_items() { return [[1, 2], [3, 4]]; }
function sort_items(&$some_list) {
    $item_count = count($some_list);
    for ($i = 1; $i < $item_count; $i++) {
        $moved_item = $some_list[$i];
        $j = $i - 1;
        while ($j >= 0 && $some_list[$j] > $moved_item) {
            $some_list[$j + 1] = $some_list[$j];
            $j--;
        }
        $some_list[$j + 1] = $moved_item;
    }
}
$item_list = [5, 3, 9, 1, 7, 3];
sort_items($item_list);
foreach ($item_list as $item_key => $item_value) { echo $item_key, '=', $item_value, ' '; }
echo "\n";

$linked_list = &$item_list;
$kept_copy = $linked_list;
$linked_list[0] = $linked_list[1] + $linked_list[2];
echo $item_list[0], ' ', $kept_copy[0], "\n";
// The array changes while a read of it waits.
$n = 0;
echo $linked_list[$linked_list[$n = 1] - 2] . ($linked_list[1] = 8) . $linked_list[1], "\n";
$linked_list[1] = $linked_list[1] . $linked_list[1];
echo $item_list[1], "\n";
// The variable itself changes in its own key.
echo $linked_list[($linked_list = [4, 5, 6]) ? 1 : 0], ' ', count($item_list), "\n";
$linked_list = $linked_list[2];
echo $item_list, "\n";
// No array.
$linked_list = 'text';
echo $linked_list[1], $linked_list[-1], "\n";
echo $linked_list[9] ?? 'none', "\n";
$linked_list = null;
echo $linked_list[1] ?? 'none', isset($linked_list[1]) ? 'set' : 'unset', "\n";
echo $linked_list[2], "|\n";
unset($linked_list);
echo $linked_list[2], "|\n";
// Arrays in it, and one a call gives.
$item_list = [[1, [2, 3]], [4, [5, 6]]];
$linked_list = &$item_list;
$inner_list = $linked_list[0][1];
$linked_list[0][1][0] = $linked_list[1][1][1];
echo $inner_list[0], $item_list[0][1][0], $linked_list[7][1] ?? '-', "\n";
echo $linked_list[0][5], "|\n";
echo pick_items()[1][0], pick_items()[0][1], pick_items()[4] ?? '-', "\n";
function change_own(&$some_list) {
    for ($i = 0; $i < 3; $i++) { $some_list[$i + 1] = $some_list[$i]; }
    return $some_list[3];
}
$first_list = [1, 2, 3, 4];
$second_list = $first_list;
echo change_own($first_list), $second_list[3], $first_list[2], "\n";
