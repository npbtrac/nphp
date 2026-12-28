<?php
// `+=` on a list beside `eval`, which any variable may share: one that can't
// be added to is still there when the script ends.
$list_one = [1, 2, 3];
function show_list() { global $list_one; echo "\nend: ", count($list_one), "\n"; }
register_shutdown_function('show_list');
eval('$added_value = 5; $list_one += [9 => 1]; $list_one += $added_value;');
