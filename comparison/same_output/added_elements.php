<?php
// Lists that are elements, changed by `foreach` with `&`.
$emptied_list = ['a' => 1, 4 => 2];
unset($emptied_list['a'], $emptied_list[4]);
$turned_list = [1, 2, 3];
next($turned_list);
$list_items = [[1, 2], $emptied_list, $turned_list, [5 => 5]];
$added_list = [1 => 7, 8 => 8];
$turn_count = 0;
foreach ($list_items as &$list_item) {
    $turn_count++;
    $list_item += $added_list;
}
unset($list_item);
foreach ($list_items as $list_item) { $list_item[] = 'last'; foreach ($list_item as $k => $v) echo $k, '=', $v, ' '; echo "\n"; }
$mixed_items = [1, 2, 3, 2.5, 4];
$added_number = 3;
foreach ($mixed_items as &$mixed_item) { $turn_count++; $mixed_item += $added_number; }
unset($mixed_item);
foreach ($mixed_items as $mixed_item) echo $mixed_item, ' ';
echo $turn_count, "\n";
function show_items() { global $list_items; echo "\nend:"; foreach ($list_items as $list_item) echo ' ', count($list_item); echo "\n"; }
register_shutdown_function('show_items');
foreach ($list_items as &$list_item) { $list_item += $added_number; }
