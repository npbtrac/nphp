<?php
// Lists that `+=` adds to through references: the list is changed where it is,
// and one that can't be added to is still there when the script ends.
$list_one = [1, 2, 3];
$list_two = [4];
function show_lists() { global $list_one, $list_two; echo "\nend: ", count($list_one), ' ', count($list_two), "\n"; }
register_shutdown_function('show_lists');
function add_lists(&$some_list, $added_value) { $some_list += $added_value; }
function add_named($list_name, $added_value) { global $$list_name; $$list_name += $added_value; }
for ($i = 0; $i < 4; $i++) {
    $list_name = $i % 2 ? 'list_one' : 'list_two';
    add_lists($$list_name, [7 + $i => 1]);
    add_named('list_one', [20 + $i => 1]);
    $kept_copy = $list_one;
    add_lists($list_one, [90 + $i => 1]);
    echo count($list_one) - count($kept_copy), ' ';
}
$list_one[] = 5;
foreach ($list_one as $k => $v) { if ($k > 19) echo $k, ' '; }
add_lists($list_one, $list_one);
$added_value = 5;
$linked_list = &$list_two;
$linked_list += [50 => 1];
add_lists($list_one, $added_value);
