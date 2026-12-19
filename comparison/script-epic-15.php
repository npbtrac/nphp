<?php
// Everything epic 15 built but include, in a loop of 1,000,000 turns:
// variables and functions found by their names, constants made while
// the script runs, eval, __FILE__, __DIR__ and __LINE__, and return
// from eval. Every name and every piece of code is put together from
// rand(), so a turn finds by name what another may not have. The code
// given to eval repeats (2,002 texts in all), and nphp keeps the code it
// read, as the overview lists. Totals that must be the same are counted
// in two ways and printed in pairs.
// include has a script of its own: its files have epic 15's lines.
$named_total = 0;
$named_check = 0;
$call_total = 0;
$call_check = 0;
$exists_count = 0;
$exists_check = 0;
$constant_total = 0;
$constant_check = 0;
$eval_total = 0;
$eval_check = 0;
$place_count = 0;
$place_check = 0;
$turn_count = 0;
define('LIMIT_0', 0);
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Variables found by their names: $$name and ${...}.
    $slot_number = rand(0, 3);
    $slot_name = 'slot_value_' . $slot_number;
    $stored_number = rand(-1000, 1000);
    $$slot_name = $stored_number;
    $named_total = $named_total + ${'slot_value_' . $slot_number} + $$slot_name;
    $named_check = $named_check + $stored_number * 2;

    // Functions found by their names: $name(), call_user_func, in any
    // case, and the values a function was called with.
    $part_number = rand(0, 3);
    $function_name = 'add_part_' . $part_number;
    $call_value = rand(0, 1000);
    $call_total = $call_total + $function_name($call_value)
        + call_user_func('ADD_PART_' . $part_number, $call_value)
        + count_values($call_value, $part_number, rand(0, 9));
    $call_check = $call_check + ($call_value + $part_number) * 2 + 3;

    // Whether a function exists, or can be called, by its name.
    $asked_number = rand(0, 5);
    if (function_exists('add_part_' . $asked_number)) { $exists_count++; }
    if (is_callable('Add_Part_' . $asked_number)) { $exists_count++; }
    $exists_check = $exists_check + 2 * ($asked_number < 4);

    // Constants made while the script runs: define, defined, constant.
    $constant_number = rand(0, 9);
    $constant_name = 'LIMIT_' . $constant_number;
    if (!defined($constant_name)) {
        define($constant_name, $constant_number * 10);
    }
    $constant_total = $constant_total + constant($constant_name) + LIMIT_0;
    $constant_check = $constant_check + $constant_number * 10;
    $other_number = rand(0, 9);
    if (defined('LIMIT_' . $other_number)) {
        $constant_total = $constant_total + constant('LIMIT_' . $other_number);
        $constant_check = $constant_check + $other_number * 10;
    }

    // eval: new code in each turn, its return, and its variables.
    $eval_number = rand(0, 1000);
    $eval_result = eval('return ' . $eval_number . ' * 2 + $slot_number;');
    eval('$eval_copy = ' . $eval_number . ';');
    $eval_total = $eval_total + $eval_result + $eval_copy;
    $eval_check = $eval_check + $eval_number * 3 + $slot_number;

    // __FILE__, __DIR__ and __LINE__.
    $place_text = __DIR__ . '/script-epic-15.php';
    if ($place_text === __FILE__) { $place_count++; }
    $place_count = $place_count + __LINE__ - __LINE__;
    $place_check++;


    // echo with several values.
    $turn_count++;
    echo $slot_name, ' ', $function_name, ' ', $constant_name, ' ', $eval_result, "\n";
}

function add_part_0($part_value) { return $part_value; }
function add_part_1($part_value) { return $part_value + 1; }
function add_part_2($part_value) { return $part_value + 2; }
function add_part_3($part_value) { return $part_value + 3; }
function count_values($first_value) {
    return func_num_args() + func_get_arg(0) - $first_value;
}
?>

totals
<?php
echo $named_total, ' ', $named_check, "\n";
echo $call_total, ' ', $call_check, "\n";
echo $exists_count, ' ', $exists_check, "\n";
echo $constant_total, ' ', $constant_check, "\n";
echo $eval_total, ' ', $eval_check, "\n";
echo $place_count, ' ', $place_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
