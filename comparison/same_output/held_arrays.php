<?php
// The variables of a scope that runs `eval`, or that links names worked
// out, may be references: a look at one must let go of its array before the
// array is written. The list takes 16 MB and the limit leaves no room for a
// second one.
ini_set('memory_limit', '30M');

function make_list($item_count) {
    $made_list = [];
    for ($i = 0; $i < $item_count; $i++) { $made_list[] = $i; }
    return $made_list;
}

function look_first($list) {
    eval('$from_eval = 1;');
    if (isset($list[6]) && !empty($list[7])) { $list[0] = 'after isset'; }
    if (isset($list)) { $list[1] = 'after isset of itself'; }
    if (!empty($list)) { $list[2] = 'after empty'; }
    if (empty($list)) { echo 'never'; } else { $list[3] = 'after not empty'; }
    if ($list == []) { echo 'never'; } else { $list[4] = 'after =='; }
    if ($list !== null) { $list[5] = 'after !=='; }
    if (isset($list, $none)) { echo 'never'; }
    if (isset($list, $from_eval)) { $list[6] = 'after two'; }
    if ($list && $from_eval) { $list[7] = 'after &&'; }
    $answer = isset($list) ? $list[8]++ : 0;
    $answer += $list === [] ? 0 : $list[9]--;
    while (isset($list[10])) { $list[10] = null; }
    for (; $list != null;) { $list[11] = 'in for'; break; }
    do { $list[12] = 'in do'; } while (!isset($list));
    return implode_some($list, 13) . ' ' . $answer;
}

function implode_some($list, $count) {
    $text = '';
    for ($i = 0; $i < $count; $i++) { $text .= $list[$i] . ', '; }
    return $text;
}

function change_linked($name) {
    global $$name;
    $own_list = make_list(1000000);
    $own_list[0] = 'written';
    if (isset($own_list[1])) { $own_list[1] = 'too'; }
    return $own_list[0] . $own_list[1];
}

echo look_first(make_list(1000000)), "\n";
echo change_linked('name_' . rand(1, 3)), "\n";
$own_list = make_list(1000000);
eval('$own_list[3] = "from eval";');
if (isset($own_list[3])) { $own_list[4] = 'after'; }
if (!$own_list) { echo 'never'; } else { eval('$own_list[5] = "eval in else";'); }
echo $own_list[3], $own_list[4], $own_list[5], "\n";
$outer_items = ['list' => $own_list];
$own_list = null;
if ($outer_items['list']) { $outer_items['list'][6] = 'nested'; }
if (isset($outer_items['list'][7]) && $outer_items['list']) { $outer_items['list'][7] = 'deeper'; }
echo $outer_items['list'][6], $outer_items['list'][7], "\n";
