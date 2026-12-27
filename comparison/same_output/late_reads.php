<?php
// Variables of scopes where any may be a reference (beside `eval`, and
// where a linked name is worked out), in the places where PHP reads a
// variable only in the step that uses it.
function read_beside_eval($first_number) {
    eval('$from_eval = 2;');
    echo min($first_number, $first_number = 5), ' ', max($first_number, $first_number++), ' ', min($from_eval, $from_eval = 1), "\n";
    switch ($missing_one) { case 1: case 'x': default: echo "default\n"; }
    switch ($missing_one) { case 1: echo 'one'; case null: echo "null\n"; break; case 3: echo 'three'; }
    switch ($missing_one) {}
    switch ($missing_one) { default: echo "only default\n"; }
    switch ($missing_one) {
        case $first_number: echo 'number';
        case $missing_two: echo "both missing\n";
    }
    switch ($first_number) { case $first_number = 9: echo 'changed ', $first_number, "\n"; break; case 6: echo "six\n"; }
    echo match ($missing_one) { default => 'match default' }, "\n";
    echo match ($missing_one) { 1, 2 => 'number', default => 'read once' }, "\n";
    echo match ($missing_one) { true => 1, false => 2, null => 'null arm' }, "\n";
    match ($first_number) { 9 => $missing_two, default => 1 };
    $not_number = NAN;
    echo "$not_number$missing_one|$not_number$missing_two$first_number|$from_eval $missing_two\n";
}
function read_beside_link($linked_name, $first_number) {
    global $$linked_name;
    echo min($first_number, $first_number = 5), ' ', max($first_number, $first_number++), "\n";
    switch ($missing_one) { case 1: case 'x': default: echo "default\n"; }
    echo match ($missing_one) { true => 1, false => 2, null => 'null arm' }, "\n";
}
set_error_handler(function ($error_level, $error_text) { echo '<', $error_text, '>'; return true; }, E_ALL ^ E_DEPRECATED);
function change_beside_eval() {
    eval('');
    $added_list = ['a' => 1, 4 => 2];
    unset($added_list['a'], $added_list[4]);
    $added_list += [1 => 7];
    $added_list[] = 1;
    foreach ($added_list as $item_key => $item_value) { echo $item_key, '=', $item_value, ' '; }
    $other_list = [2 => 'other', 9 => 'more'];
    $added_list += $other_list;
    $added_list += $added_list;
    echo count($added_list), ' ', count($other_list), "\n";
    $joined_list = [1];
    $joined_list .= $joined_list;
    $joined_text = 'ab';
    $joined_text .= $joined_text;
    $never_set .= $never_set;
    echo $joined_list, ' ', $joined_text, ' ', $never_set, "\n";
    $first_place = [];
    $second_place = [];
    $moving_name = 'first_place';
    $$moving_name[$moving_name = 'second_place'] = 1;
    echo count($first_place), ' ', count($second_place), "\n";
}
read_beside_eval(1);
read_beside_link('name_' . rand(1, 3), 9);
change_beside_eval();
// A string is given back as soon as its variable has another.
eval('$wide_text = "0123456789abcdef";');
$small_usage = memory_get_usage();
for ($i = 0; $i < 14; $i++) { $wide_text = $wide_text . $wide_text; }
$wide_text = $wide_text . 'end';
$wide_text = '';
echo memory_get_usage() < $small_usage + 100000 ? 'back' : 'held', "\n";
// Its variable is made, with no warning, before `extract` refuses it.
function take_nothing() { eval(''); echo extract($made_here); }
take_nothing();
