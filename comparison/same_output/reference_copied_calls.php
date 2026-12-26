<?php
// Small functions with parameters by reference, whose calls the compiler may replace by their bodies.
function add_into(&$total, $number) { $total += $number; }
function push_item(&$list, $item) { $list[] = $item; }
function put_key(&$list, $key, $item = 'default') { $list[$key]['in'] = $item; }
function step_it(&$number) { return $number++; }
function step_back(&$number) { ++$number; return $number; }
function swap_them(&$left, &$right) { $kept = $left; $left = $right; $right = $kept; }
function join_on(&$text, $more) { $text .= $more; $text .= $text; }
function pick_branch(&$value, $flag) { if ($flag) { $value = 'yes'; return 1; } $value = 'no'; return 2; }
function loop_it(&$sum, $count) { while ($count > 0) { $sum += $count; $count--; } }
function count_it(&$list) { return count($list); }
function set_null(&$value) { $value = null; }
function read_it(&$value) { return $value; }
$total = 1; add_into($total, 5); echo $total, "\n";
add_into($unset, 5); echo $unset, "\n"; push_item($fresh, 'a'); push_item($fresh, 'b'); echo count($fresh), $fresh[1], "\n";
$copy = $fresh; push_item($fresh, 'c'); echo count($copy), count($fresh), "\n";
put_key($fresh, 'k'); put_key($fresh, 'l', 5); echo $fresh['k']['in'], $fresh['l']['in'], count($copy), "\n";
echo step_it($total) + step_it($total) * 100, ' ', step_back($total) . step_back($total), "\n";
$left = 'l'; $right = [1, 2]; swap_them($left, $right); echo $right, count($left), "\n";
swap_them($left, $left); echo count($left), "\n";
$text = 'ab'; join_on($text, 'c'); echo $text, "\n"; $same = $text; join_on($text, $text); echo $text, $same, "\n";
add_into($total, $total); echo $total, "\n"; add_into($total, $total = 5); echo $total, "\n"; add_into($total, $total++); echo $total, "\n";
echo pick_branch($flagged, true), $flagged, pick_branch($flagged, false), $flagged, "\n";
loop_it($total, 10); echo $total, "\n"; echo count_it($left), "\n"; set_null($left); echo $left === null ? 'null' : 'set', "\n";
echo read_it($never) === null ? 'null' : 'set', isset($never) ? 'set' : 'no', "\n";
$linked = 1; $other = &$linked; add_into($linked, 4); echo $other, "\n"; add_into($other, 4); echo $linked, "\n";
$mixed = 1; swap_them($mixed, $linked); echo $mixed, $linked, $other, "\n";
function add_inside($value) { add_into($value, 1); push_item($made, $value); $kept = $made; push_item($made, 'x'); add_into($value, 1); return $value . count($kept) . count($made); }
echo add_inside(5), add_inside('7'), "\n";
function add_through(&$value) { add_into($value, 1); add_into($value, 1); }
add_through($total); echo $total, "\n";
for ($i = 0; $i < 5; $i++) { add_into($looped, $i); push_item($rows, $i); if ($i == 3) { unset($looped); } } echo $looped, count($rows), "\n";
foreach ($rows as $key => $row) { push_item($rows, $row); add_into($row, 10); add_into($key, $row); echo $key, ','; } echo count($rows), "\n";
$name = 'total'; $$name = 9; add_into($total, 1); echo $$name, "\n";
$GLOBALS['total'] = 20; add_into($total, 1); echo $GLOBALS['total'], "\n";
function trace_it(&$value, $more) { $value = $more; return $value % 0; }
const SOME = 5; add_into($total, SOME); echo $total, "\n";
$words = 'abc'; add_into($words, 1);
