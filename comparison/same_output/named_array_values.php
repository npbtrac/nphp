<?php
// The functions of epic 18's stories 4 to 6 take their values by name.
$item_list = ['first' => 10, 'second' => 20, 'third' => 30];
echo current(array: $item_list), ' ', key(array: $item_list), ' ', pos(array: $item_list), "\n";
echo next(array: $item_list), ' ', key(array: $item_list), "\n";
echo end(array: $item_list), ' ', prev(array: $item_list), ' ', reset(array: $item_list), "\n";
echo call_user_func('current', array: $item_list), ' ', call_user_func('key', array: $item_list), "\n";
function join_three($first_value, $second_value, $third_value = 'c') {
    return $first_value . $second_value . $third_value;
}
echo call_user_func_array(args: ['a', 'b'], callback: 'join_three'), "\n";
echo call_user_func_array(callback: 'join_three', args: ['x', 'y', 'z']), "\n";
$function_name = 'call_user_func_array';
echo $function_name(args: [1, 2], callback: 'join_three'), "\n";
$first_name = 'one';
$second_name = 'two';
foreach (compact(var_name: 'second_name') as $compact_key => $compact_value) {
    echo $compact_key, '=', $compact_value, ' ';
}
echo "\n";
echo extract(array: ['made_one' => 1, 'first_name' => 'changed']), ' ', $made_one, ' ', $first_name, "\n";
echo extract(flags: EXTR_SKIP, array: ['first_name' => 'kept', 'made_two' => 2]), ' ', $first_name, ' ', $made_two, "\n";
echo extract(prefix: 'with', array: ['first_name' => 'p'], flags: EXTR_PREFIX_ALL), ' ', $with_first_name, "\n";
echo count(get_defined_functions(exclude_disabled: false)['user']), "\n";
echo count(get_defined_constants(categorize: true)['user'] ?? []), "\n";
echo extract(['zz_made' => 1]), ' ', $zz_made, "\n";
// The values are worked out in the order they are written.
function show_side($shown_text, $given_value) {
    echo $shown_text, ' ';
    return $given_value;
}
echo extract(flags: show_side('flags', EXTR_SKIP), array: show_side('array', ['first_name' => 'again', 'made_three' => 3])), ' ', $first_name, ' ', $made_three, "\n";
echo extract(prefix: 'with', array: ['first_name' => 'default flags']), ' ', $first_name, "\n";
function use_local_names() {
    $local_name = 1;
    echo extract(flags: EXTR_PREFIX_ALL, prefix: 'pre', array: ['local_name' => 5, 'other' => 6]), ' ', $local_name, ' ', $pre_local_name, ' ', $pre_other, "\n";
    foreach (get_defined_vars() as $variable_name => $variable_value) {
        echo $variable_name, '=', $variable_value, ' ';
    }
    echo "\n";
}
use_local_names();
// The last line: PHP counts compact's values before it looks at the names.
echo compact(zz_unknown: 1), "\n";
