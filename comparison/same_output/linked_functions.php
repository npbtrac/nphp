<?php
// Functions chosen by variables whose names are linked: a call after that
// gives its variable itself to a parameter by reference.
function bump_it(&$number) { $number++; return $number; }
function keep_it($number) { return $number; }
function set_name($variable_name) { global $$variable_name; $$variable_name = 'bump_it'; }
function set_listed($name_items, $new_value = 'bump_it') { foreach ($name_items as $one_name) { global $$one_name; $$one_name = $new_value; } }
function set_default($variable_name = 'defaulted') { set_name($variable_name); }
function set_global($variable_name) { $global_link = &$GLOBALS[$variable_name]; $global_link = 'bump_it'; }
function set_own($name_end) {
    $chosen_name = 'keep_it'; $own_number = 1; $worked_name = 'chosen_' . $name_end;
    $own_link = &$$worked_name; $own_link = 'bump_it';
    return $chosen_name($own_number) + $own_number;
}
$number = 1;
foreach (['worked', 'written', 'listed', 'defaulted', 'global', 'named', 'found', 'passed'] as $way_name) {
    $worked = $written = $listed = $defaulted = $global = $named = $found = $passed = 'keep_it';
    $finder_name = 'set_name';
    echo $way_name, $$way_name($number), $number;
    switch ($way_name) {
        case 'worked': set_name('wor' . 'ked'); echo $worked($number); break;
        case 'written': set_name('written'); echo $written($number); break;
        case 'listed': set_listed(['listed', 'other']); echo $listed($number); break;
        case 'defaulted': set_default(); echo $defaulted($number); break;
        case 'global': set_global('global'); echo $global($number); break;
        case 'named': set_listed(new_value: 'bump_it', name_items: ['named']); echo $named($number); break;
        case 'found': $finder_name('found'); echo $found($number); break;
        case 'passed': call_user_func('set_name', 'passed'); echo $passed($number); break;
    }
    echo $number, "\n";
}
echo set_own('name'), "\n";
// A name that is no string: numbers, arrays and `null`.
${'INF'} = $list_name = 'keep_it'; ${'5'} = ${''} = ${'Array'} = 'keep_it'; ${'1'} = 'keep_it';
set_name(1e999); echo $INF($number), $number, ' '; set_name(5); echo ${'5'}($number), $number, ' ';
set_name(null); echo ${''}($number), $number, ' '; set_name(true); echo ${'1'}($number), $number, ' ';
@set_name([]); echo ${'Array'}($number), $number, "\n";
// The value a loop's variable has back may be of another type.
$counted_total = 0; $text_total = 5; $mixed_items = [1, 2]; $loop_name = rand(0, 0) ? 'x' : 'text_total';
function change_type($variable_name, $new_value) { global $$variable_name; $$variable_name = $new_value; }
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $counted_total += $turn_index; $text_total = $turn_index;
    change_type($loop_name, $turn_index % 2 ? 'text' : [$turn_index, [1.5]]);
    echo $text_total === (array) $text_total ? $text_total[1][0] + $text_total[0] : $text_total . '!', $counted_total, ' ';
    $mixed_items = [1, 2]; change_type('mixed_items', 2.5 + $turn_index); echo $mixed_items, ' ';
    change_type('turn_index', $turn_index + 0.5); echo $turn_index, ' '; $turn_index = (int) $turn_index;
}
echo $counted_total, "\n";
