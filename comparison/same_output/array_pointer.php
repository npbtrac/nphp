<?php
// The array's own pointer: current, key, next, prev, reset, end and pos.
$list = ['a' => 1, 'b' => 2, 'c' => null];
echo current($list), key($list), next($list), key($list), pos($list), "\n";
echo prev($list), key($list), end($list) === null ? 'null' : '?', key($list), "\n";
echo next($list) === false ? 'F' : '?', key($list) === null ? 'N' : '?', current($list) === false ? 'F' : '?', "\n";
echo prev($list) === false ? 'F' : '?', reset($list), key($list), "\n";
echo prev($list) === false ? 'F' : '?', key($list) === null ? 'N' : '?', "\n";
$e = [];
echo current($e) === false ? 'F' : '?', key($e) === null ? 'N' : '?', next($e) === false ? 'F' : '?', prev($e) === false ? 'F' : '?', reset($e) === false ? 'F' : '?', end($e) === false ? 'F' : '?', "\n";
$l = [1, 2, 3, 4];
next($l); next($l);
$c = $l; echo current($c), next($c), current($l), "\n";
unset($l[2]); echo current($l), key($l), "\n";
$l[] = 5; echo next($l), next($l) === false ? 'F' : '?', "\n";
$l[] = 6; echo current($l) === false ? 'F' : current($l), "\n";
foreach ($l as $v) { echo current($l) === false ? 'F' : '?'; }
echo "\n";
reset($l); while (($v = current($l)) !== false) { echo key($l), '=', $v, ' '; next($l); }
echo "\n", current([7, 8]), key(['z' => 1]), "\n";
$o = ['in' => [1, 2]]; next($o['in']); echo current($o['in']), "\n";
$n = 'l'; echo reset($$n), next($$n), current($l), "\n";
function f($p) { return next($p); } echo f([1, 2]), "\n";
echo call_user_func('current', [4]), "\n";

// A copy has a pointer of its own, and one that writes keeps its place.
$first_list = [1, 2, 3];
next($first_list);
$second_list = $first_list;
echo next($second_list), current($first_list), "\n";
$first_list[] = 4;
echo current($first_list), next($first_list), next($first_list), "\n";
$first_list[] = 5;
echo next($first_list), "\n";
next($first_list);
$second_list = $first_list;
$second_list['x'] = 6;
echo key($second_list), ' ', key($first_list) ?? 'past the end', "\n";
$sum_list = [] + $first_list;
echo key($sum_list), "\n";

// Of elements, by name, in eval, in parentheses, and given a call's value.
$deep_items = ['x' => ['p' => [1, 2, 3]]];
next($deep_items['x']['p']);
$other_items = $deep_items;
echo next($other_items['x']['p']), current($deep_items['x']['p']), key($deep_items['x']), "\n";
$list_name = 'deep_items';
$deep_items['k'] = [7, 8];
echo end($$list_name['k']), key(${'deep_items'}['k']), "\n";
eval('$eval_list = [1, 2, 3]; next($eval_list); echo current($eval_list), key($eval_list);');
echo next($eval_list), next(($eval_list)) === false ? 'false' : 'more', "\n";
function give_list() { return [4, 5, 6]; }
echo end(give_list()), "\n";
echo call_user_func('next', [1, 2]), call_user_func('key', ['a' => 5]), "\n";
$function_name = 'current';
echo $function_name([4, 5]), "\n";
foreach ($eval_list as $item_key => $list_value) { eval('echo $item_key, $list_value; next($eval_list);'); }
echo key($eval_list) ?? 'null', "\n";
