<?php
// Variables made by name (`$$name = ...`) in the scope of code that
// arrives while the script runs: an included file that names some of them,
// one that names none, and code that can reach every one of them.
function run_pieces($part_name) {
    $name_text = 'given_value';
    $$name_text = 'given';
    $name_text = 'taken_value';
    $$name_text = 'taken';
    $name_text = 'other_value';
    $$name_text = 'other';
    for ($turn_number = 0; $turn_number < 3; $turn_number++) {
        echo include __DIR__ . '/' . $part_name . '.inc', "\n";
        eval('$plain_total = $turn_number + 1;');
        $seen_text = '';
        print_own_scope('given_value');
        $name_text = 'given_value';
        $seen_text .= $$name_text . ' ';
        $name_text = 'other_value';
        $seen_text .= $$name_text . ' ';
        $name_text = 'taken_value';
        $seen_text .= ($$name_text ?? 'none') . ' ';
        $name_text = 'fresh_value';
        $seen_text .= $$name_text . ' ';
        $name_text = 'plain_total';
        echo $seen_text, $$name_text, "\n";
        eval('$name_text = "other_value"; $$name_text .= "+"; $name_text = "taken_value"; $$name_text = "again"; $fresh_value .= "!";');
    }
    eval('echo $given_value, " ", $other_value, " ", $taken_value, " ", $fresh_value, " ", $plain_total, "\n";');
}
function print_own_scope($name_text) {
    // Its own scope has none of them.
    echo isset($$name_text) ? 'set' : 'unset', ' ';
}
run_pieces('made_variables_part');
// The same names at the top, with none made before.
$part_name = 'made_variables_part';
$given_value = 'top';
$taken_value = 'own';
echo include __DIR__ . '/' . $part_name . '.inc', "\n";
$name_text = 'fresh_value';
echo $given_value, ' ', isset($taken_value) ? 'set' : 'unset', ' ', $$name_text, "\n";
