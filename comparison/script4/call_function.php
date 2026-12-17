<?php
// Script 4: what epics 12 to 17 built, in every turn of a loop that
// runs 100,000 times. Each turn does Script 3's work, with values that
// change type, through functions the loop calls directly, by their name
// ($name(...) and call_user_func) and by themselves. It reads and makes
// variables and constants found by their names, runs an included file
// and checks where it is (__FILE__, __DIR__, __LINE__). It reads a
// variable that has no value with @ and gives a notice of its own; an
// error handler, set and taken back in the turn, takes both and counts
// them. It changes and reads settings, the error level, the memory limit
// and the time limit, and looks at its memory. It works on the turn's
// number with `**`, `<<`, `&` and a number written in hex (epic 17,
// story 2), and adds to its totals with `+=`, `.=` and `++` before a
// variable (story 3). It chooses with `? :`, `??` and `<=>` (story 4), and
// writes a label as "n{$loop_value}" and reads its first character (story 5).
// It makes a float a whole number with (int), and asks with isset and
// empty about a variable that only some turns give a value, which unset
// takes away again (story 6). It picks what it adds with switch, which
// falls through a case, and match, and counts down with do ... while,
// where one turn goes on with continue (story 7).
// Then code from eval does all of that work again, on the same variables.
// The last turn gives a function for the end, which prints the count
// (twice: once from the turn, once from eval). At its end the script gives
// a notice that the handler leaves to PHP, which prints it with its file
// and line.
function check_even($loop_value) {
    return $loop_value % 2 == 0;
}
function add_scaled($float_total, $loop_value) {
    $scaled_value = $loop_value / SCALE_DIVISOR;
    return $float_total + $scaled_value;
}
function make_label($loop_value) {
    if (func_num_args() > 1) {
        return func_get_arg(1) . $loop_value;
    }
    return 'n' . $loop_value;
}
function count_down($step_count) {
    if ($step_count <= 0) {
        return 0;
    }
    return 1 + count_down($step_count - 1);
}
function take_message($error_level, $error_message) {
    return $error_message !== 'done';
}
function print_count($message_count) {
    echo 'messages: ', $message_count, "\n";
}
$label_function = 'make_label';
$float_total = 0.5;
$last_label = '';
$even_count = $place_count = $message_count = $memory_count = 0;
$depth_total = $eval_total = $part_total = $bits_total = $choice_total = $letter_count = 0;
$whole_total = $given_count = $empty_count = $pick_total = 0;
$setting_text = '';
// The code eval runs in each turn: the same work as the turn itself.
$turn_code = 'set_time_limit(30);
ini_set(\'display_errors\', \'1\');
$setting_text = ini_set(\'memory_limit\', \'16M\');
error_reporting(E_ALL);
set_error_handler(\'take_message\');
if (!defined(\'SCALE_DIVISOR\')) {
    define(\'SCALE_\' . \'DIVISOR\', 8);
}
$loop_value = $loop_index % 100;
if (check_even($loop_value)) {
    $float_total = add_scaled($float_total, $loop_value);
    ++$even_count;
} elseif ($loop_value < 10) {
    $loop_value = $label_function($loop_value);
    $last_label = $loop_value;
} else {
    $loop_value = call_user_func(\'make_label\', $loop_value, \'m\');
}
if (__FILE__ === __DIR__ . \'/call_function.php\' && __LINE__ > 0) {
    $place_count++;
}
$hidden_value = @$missing_value;
trigger_error(\'turn\', E_USER_NOTICE);
$message_count += 2;
$depth_total += count_down($loop_index % 4);
$name_text = \'eval_\';
$name_text .= \'value\';
$$name_text = $loop_index % 7;
$part_total += include __DIR__ . \'/part.php\';
$bits_total += (($loop_index & 0xFF) << 2) + 2 ** ($loop_index % 5);
$choice_total += ($loop_index % 3 ? 1 : 2) + ($missing_value ?? 5) + ($loop_index <=> 50000);
$label_text = "n{$loop_value}";
if ($label_text[0] === \'n\') {
    $letter_count++;
}
$whole_total += (int) ($loop_index / 8);
if ($loop_index % 3 == 0) {
    $given_value = $loop_index % 2;
}
if (isset($given_value)) {
    $given_count++;
}
if (empty($given_value)) {
    $empty_count++;
}
unset($given_value);
switch ($loop_index % 5) {
    case 0:
        $pick_total += 3;
    case 1:
        $pick_total++;
        break;
    default:
        $pick_total += match ($loop_index % 3) {
            0 => 1,
            1, 2 => 2,
        };
}
$steps_left = 3;
do {
    if ($steps_left == 2) {
        continue;
    }
    $pick_total += $steps_left;
} while (--$steps_left > 0);
if (function_exists(\'make_label\') && is_callable($label_function) && constant(\'SCALE_DIVISOR\') == 8) {
    $setting_text = ini_get(\'memory_limit\');
}
if (memory_get_usage() < 8 * 1024 * 1024) {
    $memory_count++;
}
restore_error_handler();
if ($loop_index == 99999) {
    register_shutdown_function(\'print_count\', $message_count);
}
return $eval_value * 2;
';
for ($loop_index = 0; $loop_index < 100000; $loop_index++) {
    set_time_limit(30);
    ini_set('display_errors', '1');
    $setting_text = ini_set('memory_limit', '16M');
    error_reporting(E_ALL);
    set_error_handler('take_message');
    if (!defined('SCALE_DIVISOR')) {
        define('SCALE_' . 'DIVISOR', 8);
    }
    $loop_value = $loop_index % 100;
    if (check_even($loop_value)) {
        $float_total = add_scaled($float_total, $loop_value);
        ++$even_count;
    } elseif ($loop_value < 10) {
        $loop_value = $label_function($loop_value);
        $last_label = $loop_value;
    } else {
        $loop_value = call_user_func('make_label', $loop_value, 'm');
    }
    if (__FILE__ === __DIR__ . '/call_function.php' && __LINE__ > 0) {
        $place_count++;
    }
    $hidden_value = @$missing_value;
    trigger_error('turn', E_USER_NOTICE);
    $message_count += 2;
    $depth_total += count_down($loop_index % 4);
    $name_text = 'eval_';
    $name_text .= 'value';
    $$name_text = $loop_index % 7;
    $eval_total += eval($turn_code);
    $part_total += include __DIR__ . '/part.php';
    $bits_total += (($loop_index & 0xFF) << 2) + 2 ** ($loop_index % 5);
    $choice_total += ($loop_index % 3 ? 1 : 2) + ($missing_value ?? 5) + ($loop_index <=> 50000);
    $label_text = "n{$loop_value}";
    if ($label_text[0] === 'n') {
        $letter_count++;
    }
    $whole_total += (int) ($loop_index / 8);
    if ($loop_index % 3 == 0) {
        $given_value = $loop_index % 2;
    }
    if (isset($given_value)) {
        $given_count++;
    }
    if (empty($given_value)) {
        $empty_count++;
    }
    unset($given_value);
    switch ($loop_index % 5) {
        case 0:
            $pick_total += 3;
        case 1:
            $pick_total++;
            break;
        default:
            $pick_total += match ($loop_index % 3) {
                0 => 1,
                1, 2 => 2,
            };
    }
    $steps_left = 3;
    do {
        if ($steps_left == 2) {
            continue;
        }
        $pick_total += $steps_left;
    } while (--$steps_left > 0);
    if (function_exists('make_label') && is_callable($label_function) && constant('SCALE_DIVISOR') == 8) {
        $setting_text = ini_get('memory_limit');
    }
    if (memory_get_usage() < 8 * 1024 * 1024) {
        $memory_count++;
    }
    restore_error_handler();
    if ($loop_index == 99999) {
        register_shutdown_function('print_count', $message_count);
    }
}
$label_name = 'last_label';
eval('eval(\'echo $even_count, " ", $float_total, " ", $$label_name, "\n";\');');
echo $place_count, ' ', $setting_text, ' ', $depth_total, ' ', $eval_total, ' ', $part_total, ' ', $memory_count, ' ', $bits_total, ' ', $choice_total, ' ', $letter_count, ' ', $whole_total, ' ', $given_count, ' ', $empty_count, ' ', $pick_total, "\n";
if (memory_get_peak_usage() < 8 * 1024 * 1024) {
    echo "peak under 8 MB\n";
} else {
    echo "peak over 8 MB\n";
}
set_error_handler('take_message');
trigger_error('done', E_USER_NOTICE);
