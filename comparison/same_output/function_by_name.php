<?php
// A function found by its name (`$name(...)`, `call_user_func`,
// `function_exists`, `is_callable`) and the values of a call
// (`func_num_args`, `func_get_arg`), epic 15, story 3.

// The ticket's script.
function add_tax($net_price, $tax_percent) {
    return $net_price + $net_price * $tax_percent / 100;
}
$function_name = 'add_tax';
echo $function_name(100, 8), ' ', call_user_func('add_tax', 200, 5), "\n";
if (function_exists($function_name)) {
    echo 'found', "\n";
}

// Names in any case, and with a leading `\`.
function Join_Words($first_word, $second_word) {
    return $first_word . '-' . $second_word;
}
$mixed_name = 'JOIN_words';
$slash_name = '\join_words';
echo $mixed_name('a', 'b'), ' ', $slash_name('c', 'd'), ' ', call_user_func('\JOIN_WORDS', 'e', 'f'), "\n";

// nphp's own functions by name, and call_user_func inside itself.
$random_name = 'RAND';
echo $random_name(4, 4), ' ', call_user_func('rand', '7', 7), ' ', call_user_func('call_user_func', 'rand', 2, 2), "\n";
$exists_name = 'function_exists';
echo $exists_name('rand'), $exists_name('\rand'), $exists_name('\\\\rand') === false, $exists_name('nope') === false, $exists_name(5) === false, "\n";
echo is_callable('Function_Exists'), is_callable(5) === false, is_callable(null) === false, call_user_func('is_callable', 'call_user_func'), function_exists('func_get_arg'), "\n";

// A function that calls itself by its name.
function sum_down($count_left) {
    if ($count_left == 0) {
        return 0;
    }
    $own_name = 'sum_down';
    return $count_left + $own_name($count_left - 1);
}
echo sum_down(1000), "\n";

// An included file's function, found once its include has run.
echo function_exists('format_price') === false, "\n";
include 'function_helpers.inc';
$helper_name = 'FORMAT_PRICE';
echo function_exists('format_price'), ' ', $helper_name(2), ' ', call_user_func('scale_price', 4, 2), "\n";

// The values of a call: as many as the parameters, and more.
function list_values($first_value) {
    $first_value = 'changed';
    $value_text = func_num_args() . ':';
    $value_index = 0;
    while ($value_index < func_num_args()) {
        $value_text = $value_text . func_get_arg($value_index) . ',';
        $value_index++;
    }
    return $value_text;
}
$list_name = 'list_values';
echo list_values(1), ' ', list_values('a' . 'b', 2.5, true, null), ' ', call_user_func('list_values', 'c', 'd'), ' ', $list_name('e', 'f', 'g'), "\n";
function count_values() {
    return func_num_args();
}
function add_first_two($first_value) {
    return func_get_arg('1') + func_get_arg(0);
}
echo count_values(), ' ', count_values(1, 2), ' ', add_first_two(5, 6), "\n";

// Many calls by name in a loop.
$call_total = 0;
for ($call_index = 0; $call_index < 1000; $call_index++) {
    $call_total = $call_total + call_user_func('count_values', $call_index, 'x' . $call_index);
}
echo $call_total, "\n";
