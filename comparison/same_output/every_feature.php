<?php
// What epics 12 to 17 built, in every turn of a loop that runs 1,000
// times (until improvement 12.1, the comparison's Script 4). rand() chooses the numbers, the letter and the
// files of each turn, so nothing a turn worked out, and no code it
// compiled, serves the next one. Each turn works on
// values that change type, through functions the loop calls directly, by
// their name ($name(...) and call_user_func) and by themselves. It reads
// and makes variables and constants found by their names, includes one of
// five files, requires one of five others once and calls the function that
// file declares, and checks where it is (__FILE__, __DIR__, __LINE__). It
// reads a variable that has no value with @ and gives a notice of its
// own; an error handler, set and taken back in the turn, takes both and
// counts them. It changes and reads settings, the error level, the memory
// limit and the time limit, and looks at its memory. From epic 17 come
// `**`, `<<`, `&` and a number in hex (story 2); `+=`, `.=` and `++`
// before a variable (story 3); `? :`, `??` and `<=>` (story 4); a label
// as "{$label_letter}{$loop_value}", its first character and a heredoc
// (story 5); (int), isset, empty and unset (story 6); and switch, which
// falls through a case, match, and do ... while with a continue (story 7).
// Then code from eval does all of that work again on the same random
// numbers, written into its text, with totals of its own: at the end each
// must be the turn's. In a compiled program the turn is machine code and
// the eval is interpreted, so each checks the other.
// The last turn gives a function for the end, which prints the count
// (twice: once from the turn, once from eval). At its end the script gives
// a notice that the handler leaves to PHP, which prints it with its file
// and line. What it prints is the same in every run.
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
// Whether the turns and their evals came to the same total.
function print_total($total_name, $turn_total, $eval_total) {
    echo $total_name, $turn_total === $eval_total ? ': same' : ": turn $turn_total, eval $eval_total", "\n";
}
$label_function = 'make_label';
$letter_text = 'abcdefghij';
$float_total = $float_check = 0.5;
$last_total = $last_check = '';
$place_count = $message_count = $memory_count = $setting_count = $letter_count = $eval_total = 0;
$even_total = $even_check = 0;
$depth_total = $depth_check = 0;
$named_total = $named_check = 0;
$included_total = $included_check = 0;
$required_total = $required_check = 0;
$bits_total = $bits_check = 0;
$choice_total = $choice_check = 0;
$whole_total = $whole_check = 0;
$given_total = $given_check = 0;
$empty_total = $empty_check = 0;
$pick_total = $pick_check = 0;
for ($loop_index = 0; $loop_index < 1000; $loop_index++) {
    $random_number = rand(1, 1000000);
    $compared_number = rand(1, 1000000);
    $small_limit = rand(10, 30);
    $named_divisor = rand(3, 9);
    $shift_count = rand(2, 5);
    $limit_seconds = rand(30, 60);
    $limit_text = rand(16, 32) . 'M';
    $label_letter = $letter_text[rand(0, 9)];
    $included_file = rand(1, 5);
    $required_file = rand(1, 5);
    // The same work as the turn, with this turn's numbers, letters and files
    // written into it: no turn's code is the same as another's.
    $turn_code = <<<CODE
\$eval_number = {$random_number};
set_time_limit({$limit_seconds});
ini_set('display_errors', '1');
ini_set('memory_limit', '{$limit_text}');
error_reporting(E_ALL);
set_error_handler('take_message');
if (!defined('SCALE_DIVISOR')) {
    define('SCALE_' . 'DIVISOR', rand(2, 9));
}
\$loop_value = \$eval_number % 100;
if (check_even(\$loop_value)) {
    \$float_check = add_scaled(\$float_check, \$loop_value);
    ++\$even_check;
} elseif (\$loop_value < {$small_limit}) {
    \$loop_value = \$label_function(\$loop_value);
    \$last_check = \$loop_value;
} else {
    \$loop_value = call_user_func('make_label', \$loop_value, '{$label_letter}');
    \$last_check = \$loop_value;
}
if (__FILE__ === __DIR__ . '/every_feature.php' && __LINE__ > 0) {
    \$place_count++;
}
\$hidden_value = @\$missing_value;
trigger_error('{$label_letter}', E_USER_NOTICE);
\$message_count += 2;
\$depth_check += count_down(\$eval_number % 4);
\$name_text = 'named_';
\$name_text .= 'value';
\$\$name_text = \$eval_number % {$named_divisor};
\$named_check += \$named_value;
\$included_number = \$eval_number;
\$included_check += include __DIR__ . '/included_{$included_file}.inc';
require_once __DIR__ . '/required_{$required_file}.inc';
\$required_check += work_required_{$required_file}(\$eval_number);
\$bits_check += ((\$eval_number & 0xFF) << {$shift_count}) + 2 ** (\$eval_number % 5);
\$choice_check += (\$eval_number % 3 ? 1 : 2) + (\$missing_value ?? {$small_limit}) + (\$eval_number <=> {$compared_number});
\$label_text = "{$label_letter}{\$loop_value}";
if (\$label_text[0] === '{$label_letter}') {
    \$letter_count++;
}
\$whole_check += (int) (\$eval_number / {$named_divisor});
if (\$eval_number % 3 == 0) {
    \$given_value = \$eval_number % 2;
}
if (isset(\$given_value)) {
    \$given_check++;
}
if (empty(\$given_value)) {
    \$empty_check++;
}
unset(\$given_value);
switch (\$eval_number % 5) {
    case 0:
        \$pick_check += {$small_limit};
    case 1:
        \$pick_check++;
        break;
    default:
        \$pick_check += match (\$eval_number % 3) {
            0 => {$shift_count},
            1, 2 => {$limit_seconds},
        };
}
\$steps_left = {$shift_count};
do {
    if (\$steps_left == 2) {
        continue;
    }
    \$pick_check += \$steps_left;
} while (--\$steps_left > 0);
if (function_exists('make_label') && is_callable(\$label_function) && constant('SCALE_DIVISOR') > 1 && ini_get('memory_limit') === '{$limit_text}') {
    \$setting_count++;
}
if (memory_get_usage() < 8 * 1024 * 1024) {
    \$memory_count++;
}
restore_error_handler();
if (\$loop_index == 999) {
    register_shutdown_function('print_count', \$message_count);
}
return \$named_value * 2;
CODE;
    set_time_limit($limit_seconds);
    ini_set('display_errors', '1');
    ini_set('memory_limit', $limit_text);
    error_reporting(E_ALL);
    set_error_handler('take_message');
    if (!defined('SCALE_DIVISOR')) {
        define('SCALE_' . 'DIVISOR', rand(2, 9));
    }
    $loop_value = $random_number % 100;
    if (check_even($loop_value)) {
        $float_total = add_scaled($float_total, $loop_value);
        ++$even_total;
    } elseif ($loop_value < $small_limit) {
        $loop_value = $label_function($loop_value);
        $last_total = $loop_value;
    } else {
        $loop_value = call_user_func('make_label', $loop_value, $label_letter);
        $last_total = $loop_value;
    }
    if (__FILE__ === __DIR__ . '/every_feature.php' && __LINE__ > 0) {
        $place_count++;
    }
    $hidden_value = @$missing_value;
    trigger_error($label_letter, E_USER_NOTICE);
    $message_count += 2;
    $depth_total += count_down($random_number % 4);
    $name_text = 'named_';
    $name_text .= 'value';
    $$name_text = $random_number % $named_divisor;
    $named_total += $named_value;
    $eval_total += eval($turn_code);
    $included_number = $random_number;
    $included_total += include __DIR__ . '/included_' . $included_file . '.inc';
    require_once __DIR__ . '/required_' . $required_file . '.inc';
    $required_function = 'work_required_' . $required_file;
    $required_total += $required_function($random_number);
    $bits_total += (($random_number & 0xFF) << $shift_count) + 2 ** ($random_number % 5);
    $choice_total += ($random_number % 3 ? 1 : 2) + ($missing_value ?? $small_limit) + ($random_number <=> $compared_number);
    $label_text = "{$label_letter}{$loop_value}";
    if ($label_text[0] === $label_letter) {
        $letter_count++;
    }
    $whole_total += (int) ($random_number / $named_divisor);
    if ($random_number % 3 == 0) {
        $given_value = $random_number % 2;
    }
    if (isset($given_value)) {
        $given_total++;
    }
    if (empty($given_value)) {
        $empty_total++;
    }
    unset($given_value);
    switch ($random_number % 5) {
        case 0:
            $pick_total += $small_limit;
        case 1:
            $pick_total++;
            break;
        default:
            $pick_total += match ($random_number % 3) {
                0 => $shift_count,
                1, 2 => $limit_seconds,
            };
    }
    $steps_left = $shift_count;
    do {
        if ($steps_left == 2) {
            continue;
        }
        $pick_total += $steps_left;
    } while (--$steps_left > 0);
    if (function_exists('make_label') && is_callable($label_function) && constant('SCALE_DIVISOR') > 1 && ini_get('memory_limit') === $limit_text) {
        $setting_count++;
    }
    if (memory_get_usage() < 8 * 1024 * 1024) {
        $memory_count++;
    }
    restore_error_handler();
    if ($loop_index == 999) {
        register_shutdown_function('print_count', $message_count);
    }
}
echo $place_count, ' ', $message_count, ' ', $memory_count, ' ', $setting_count, ' ', $letter_count, "\n";
print_total('even', $even_total, $even_check);
print_total('float', $float_total, $float_check);
print_total('last', $last_total, $last_check);
print_total('depth', $depth_total, $depth_check);
print_total('named', $named_total, $named_check);
print_total('included', $included_total, $included_check);
print_total('required', $required_total, $required_check);
print_total('bits', $bits_total, $bits_check);
print_total('choice', $choice_total, $choice_check);
print_total('whole', $whole_total, $whole_check);
print_total('given', $given_total, $given_check);
print_total('empty', $empty_total, $empty_check);
print_total('pick', $pick_total, $pick_check);
print_total('eval', $eval_total, $named_total * 2);
// 1,000 random numbers: half of them even, give or take far more than
// chance does.
echo $even_total > 350 && $even_total < 650 ? "random\n" : "not random: $even_total\n";
$code_name = 'place_count';
eval('eval(\'echo $$code_name, "\n";\');');
if (memory_get_peak_usage() < 8 * 1024 * 1024) {
    echo "peak under 8 MB\n";
} else {
    echo "peak over 8 MB\n";
}
set_error_handler('take_message');
trigger_error('done', E_USER_NOTICE);
