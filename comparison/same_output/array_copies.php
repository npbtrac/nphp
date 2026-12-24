<?php
// Arrays are values, and no copy is made before one of two changes. The
// list takes 16 MB and the limit leaves no room for a second one: a write
// that copies it for nothing ends the script, in PHP and in nphp.
ini_set('memory_limit', '30M');

function read_item($given_list, $item_index) { return $given_list[$item_index]; }
function count_list($given_list) { return count($given_list); }
function give_back($given_list) { return $given_list; }
function make_list($item_count) {
    $made_list = [];
    for ($item_index = 0; $item_index < $item_count; $item_index++) { $made_list[] = $item_index; }
    return $made_list;
}
function change_inside($item_count) {
    $own_list = make_list($item_count);
    $own_list[3] = 'inside';
    $list_name = 'own_list';
    $$list_name[4] = 'by name inside';
    eval('$own_list[5] = "eval inside";');
    return $own_list[3] . ', ' . $own_list[4] . ', ' . $own_list[5];
}

echo change_inside(1000000), "\n";
$big_list = make_list(1000000);
echo count($big_list), ' ', read_item($big_list, 7), ' ', count_list($big_list), "\n";
$big_list[0] = 'after calls';

// Shared, then let go of.
$other_list = $big_list;
echo $other_list[0], ' ', $other_list === $big_list ? 'same' : 'different', "\n";
unset($other_list);
$big_list[1] = 'after unset';
$other_list = give_back($big_list);
$other_list = null;
$big_list[2] = 'after null';

// Looked at in every way.
if ($big_list) { $big_list[3] = 'after if'; }
$is_filled = $big_list ? 'filled' : 'empty';
$big_list[4] = 'after ?:';
if ($big_list == 5 || $big_list === null) { echo "never\n"; }
$big_list[5] = 'after ==';
if (isset($big_list[6]) && !empty($big_list[7])) { $big_list[6] = 'after isset'; }
$found_value = $big_list['none'] ?? 'nothing';
$big_list[7] = 'after ??';
$big_list = $big_list;
$big_list[8] = 'after itself';

// By name, from eval, and through calls by name.
$list_name = 'big_list';
$item_index = 9;
$$list_name[$item_index] = 'by name';
$$list_name[10] .= ' joined';
$$list_name[11]++;
$$list_name[] = 'added by name';
unset($$list_name[12]);
$$list_name[13] ??= 'never';
echo count($big_list), ' ', $big_list[1000000], ' ', $big_list[13], "\n";
eval('$big_list[13] = "eval"; $big_list[] = 5;');
eval('$$list_name[14] = "eval by name";');
eval('$made_list = $big_list; unset($made_list); $big_list[15] = "eval, shared before";');
$function_name = 'count_list';
echo $function_name($big_list), ' ';
$big_list[16] = 'after a call by name';
echo call_user_func('count_list', $big_list), ' ', call_user_func('read_item', $big_list, 16), "\n";
$big_list[17] = 'after call_user_func';

// In another array.
$outer_items = ['list' => $big_list, 'name' => 'outer'];
$big_list = null;
$outer_items['list'][18] = 'nested';
$outer_items['list'][] = 6;
echo count($outer_items['list']), ' ', $outer_items['name'], "\n";
if (isset($outer_items['list'][18]) && $outer_items['list']) { $outer_items['list'][19] = 'after isset'; }
$big_list = $outer_items['list'];
unset($outer_items['list']);
$big_list[20] = 'taken out';

for ($item_index = 0; $item_index < 22; $item_index++) {
    echo $item_index, ': ', $big_list[$item_index] ?? '-', "\n";
}
echo $is_filled, ' ', $found_value, "\n";
