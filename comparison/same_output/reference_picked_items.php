<?php
// Elements given by reference by functions, and taken with `&`.
function &pick_item(&$list, $key) { return $list[$key]; }
function &pick_deep(&$list, $first, $second = 'b') { return $list[$first][$second]; }
function &pick_local($list, $key) { return $list[$key]; }
function &pick_added(&$list, $key) { $list['n'] = $key; return $list[$key + 1]; }
function &pick_two(&$list, $key) { if ($key > 1) { return $list[$key]; } return $list[0]; }
function show_items($label, $list) { echo $label, ':'; foreach ($list as $key => $value) { echo ' ', $key, '='; if ($value === null) echo 'null'; else echo $value; } echo "\n"; }
$list = [1, 2, 3];
$one = &pick_item($list, 1); $one = 'x'; show_items('a', $list); unset($one);
$new = &pick_item($list, 7); show_items('b', $list); $new = 5; show_items('c', $list); unset($new);
echo pick_item($list, 2), pick_item($list, 0) + 4, "\n";
$copy = pick_item($list, 0); $copy = 'no'; show_items('d', $list);
pick_item($list, 'made'); show_items('e', $list);
$deep = [['b' => 1, 'c' => 2]];
$in = &pick_deep($deep, 0); $in = 'deep'; show_items('f', $deep[0]); $in = &pick_deep($deep, 0, 'c'); $in .= '!'; show_items('g', $deep[0]); unset($in);
$new = &pick_deep($fresh, 'x', 'y'); $new = 3; show_items('h', $fresh['x']); unset($new);
$loc = &pick_local($list, 0); $loc = 'changed'; show_items('i', $list); unset($loc);
$add = &pick_added($list, 0); $add = 'added'; show_items('j', $list); unset($add);
$two = &pick_two($list, 1); $two = 'two'; show_items('k', $list); $two = &pick_two($list, 2); $two = 'TWO'; show_items('l', $list); unset($two);
function use_inside() { $own = [4, 5, 6]; for ($i = 0; $i < 3; $i++) { $item = &pick_item($own, $i); $item += $i; $sum = &pick_item($own, 2 - $i); $sum *= 2; } show_items('m', $own); return $item; }
echo use_inside(), "\n";
$list = [1, 2, 3]; $copy = $list; $one = &pick_item($list, 0); $one = 9; show_items('n', $list); show_items('o', $copy);
$list = &pick_item($list, 0); echo $list, "\n"; unset($list);
$list = [[1, 2], [3]]; $list2 = [0]; $list2[0] = &pick_item($list, 1); $list2[0][] = 'z'; show_items('p', $list[1]);
function add_one(&$number) { $number++; } $nums = [1, 2]; add_one(pick_item($nums, 1)); show_items('q', $nums);
$text = 'abc'; $k = 0; $x = 5; $x = &pick_item($nums, $x); show_items('r', $nums);
foreach (pick_item($list, 0) as $value) echo $value; echo "\n";
$n = null; $z = &pick_item($n, 0); $z = 1; show_items('s', $n);
$num = 5; $w = &pick_item($num, 0); echo "end\n"; $str = 'text'; $v = &pick_item($str, 0); echo "never\n";
