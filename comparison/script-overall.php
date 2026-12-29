<?php
// Some of what each epic built, together in a loop of 1,000,000 turns.
// Each epic adds its lines. Every number comes from rand(). include has
// a script of its own: a file is slowest the first time, and a loop would
// only show the times after it.
const BASE_NUMBER = 7;
$number_total = 0;
$number_check = 0;
$turn_count = 0;
$mixed_total = 0.5;
$mixed_check = 0.5;
$label_count = 0;
$call_total = 0;
$name_total = 0;
$name_check = 0;
$call_check = 0;
$notice_total = 0;
$notice_check = 0;
$form_total = 0;
$form_check = 0;
$item_total = 0;
$item_check = 0;
$item_pair = [1, 2];
$default_total = 0;
$default_check = 0;
$shared_total = 0;
$counted_calls = 0;
$global_total = 0;
$shared_check = 0;
$north_total = 0;
$south_total = 0;
$changed_total = 0;
$changed_check = 0;
$shared_list = [];
$math_total = 0;
$math_check = 0;
$look_total = 0;
$look_check = 0;
$shifted_total = 0;
$shifted_check = 0;
if (!function_exists('shift_number')) {
    function shift_number(int $given_number, int $shift_size): int {
        return $given_number + $shift_size;
    }
}
set_error_handler('take_notice');
$piece_items = ['', '42', '7', 'a1', '-', 'hello', 'World', 'xyz'];
$kind_total = 0;
$kind_check = 0;
$closure_total = 0;
$closure_check = 0;
$outside_number = rand(1, 9);
$add_outside = function ($some_number) use ($outside_number) {
    return $some_number + $outside_number;
};
$scale_outside = fn($some_number) => $some_number * $outside_number;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Epic 12: rand, +, ++, for, <, echo, text outside the tags.
    $first_number = rand(-1000000, -1) + rand(0, 1000000);
    $shown_number = rand(1, 100) + rand(1, 100);
    $number_total = $number_total + $first_number + $shown_number;
    $number_check = $shown_number + $first_number + $number_check;
    $end_number = rand(1, 5);
    for ($inner_index = 0; $inner_index < $end_number; $inner_index++) {
        $number_total = $number_total + $inner_index;
        $number_check = $inner_index + $number_check;
        $first_number++;
    }
    echo $first_number;
    ?> first
<?php
    // Epic 13: floats, strings, comparisons, if, elseif, else, while, --.
    $eighths = rand(-8000, 8000) / 8;
    $mixed_total = $mixed_total + $eighths * 2 - 0.5;
    $mixed_check = $mixed_check + $eighths + $eighths - 0.5;
    $label_text = 'n' . $end_number . ' ' . $eighths;
    if ($end_number == '1' && $eighths >= 0) {
        $label_count++;
    } elseif ($label_text < 'n3') {
        $label_count--;
    } else {
        $label_count = $label_count + 2;
    }
    $while_index = rand(0, 3);
    while ($while_index > 0) {
        $while_index--;
    }
    echo $label_text, "\n";
    // Epic 14: functions, return, and a function that calls itself.
    $call_number = rand(0, 6);
    $call_total = $call_total + add_numbers($call_number, $end_number) + count_down($call_number);
    $call_check = $call_check + $call_number + $end_number + $call_number * ($call_number + 1) / 2;
    $turn_count++;
    // Epic 15: a variable and a function found by their names.
    $name_number = rand(0, 1);
    $value_name = 'name_value_' . $name_number;
    $$value_name = rand(0, 6);
    $function_name = $name_number ? 'add_numbers' : 'count_down';
    $name_total = $name_total + $function_name($$value_name, $name_number);
    $name_check = $name_check + ($name_number ? $$value_name + 1 : count_down($$value_name));
    // Epic 16: a notice the script's handler takes, a variable with no
    // value read with @, and a setting read.
    $notice_number = rand(0, 1);
    if ($notice_number) {
        trigger_error('notice ' . $call_number, E_USER_NOTICE);
    }
    $notice_total = $notice_total + @$missing_value + ($notice_number && ini_get('display_errors') === '1');
    $notice_check = $notice_check + $notice_number;
    // Epic 17: operators on bits, giving a value in other ways, ? :, ??
    // and <=>, a string with a variable in it and one of its characters,
    // casts, isset, switch, match, do ... while and continue.
    $form_number = rand(0, 0xFF);
    $form_total += ($form_number << 2) + ($form_number & 7) + ($form_number >> 3) * 8;
    $form_check += $form_number * 5;
    $form_text = "f{$form_number}";
    $form_text .= '!';
    $form_total += (int) ($form_text[0] === 'f') + (int) ($form_number . ' of 255');
    $form_check += 1 + $form_number;
    $form_kind = $form_number % 4;
    $form_part = $form_kind > 1 ? $form_kind : null;
    $form_total += ($form_part ?? $form_kind) + isset($form_part) + ($form_kind <=> 1);
    $form_check += $form_kind + ($form_kind > 1) * 2 - ($form_kind < 1);
    switch ($form_kind) {
        case 0:
            $form_total += 5;
            break;
        case 1:
            $form_total += 6;
            // It goes on into the next case.
        default:
            $form_total += 7;
    }
    $form_total += match ($form_kind) { 0 => 8, 1, 2 => 9, default => 10 };
    $form_check += 7 + ($form_kind == 1) * 6 - ($form_kind == 0) * 2;
    $form_check += 8 + ($form_kind > 0) + ($form_kind > 2);
    $form_index = 0;
    do {
        if (++$form_index == 2) { continue; }
        $form_total++;
    } while ($form_index <= $form_kind);
    $form_check += $form_kind + ($form_kind == 0);
    // Epic 18: an array written out, one that grows, elements read and
    // written by their keys, in a string and in arrays in it, count, a
    // function that gives back a changed copy, two values swapped, and a
    // total by its key in $GLOBALS.
    $item_number = rand(0, 9);
    $item_list = [$item_number, 'name' => $form_text];
    $item_list[] = $form_kind;
    $item_total += $item_list[0] + $item_list[1] + count($item_list);
    $item_check += $item_number + $form_kind + 3;
    $kept_items[$item_number]['last'] = $form_number;
    $item_total += $kept_items[$item_number]['last'] + ("$item_list[name]" === $form_text);
    $item_total += isset($item_list['none']) ? 1 : $item_list['none'] ?? 2;
    $item_check += $form_number + 3;
    $changed_list = change_item($item_list, $form_number);
    $item_total += $changed_list[0] - $item_list[0];
    $item_check += $form_number - $item_number;
    foreach ($changed_list as $item_key => $item_value) {
        if ($item_key === 'name') { continue; }
        $item_total += $item_value;
    }
    $item_total += next($item_list) === $form_text ? key($item_list) === 'name' : 5;
    $item_check += $form_number + $form_kind + 1;
    [$form_kind, $item_number] = [$item_number, $form_kind];
    [$item_place, $form_place] = $item_pair;
    $item_total += $form_kind * 2 + $item_number + $item_place;
    $item_check += $form_kind + $form_kind + $item_number + $form_place - 1;
    $GLOBALS['item_total'] += $form_number;
    $item_check += $form_number;
    // Epic 19: a default value used and not, arguments by name, to a
    // function found by its name too, default values worked out when the
    // call needs them, and a function declared inside an if, with types.
    $step_number = rand(1, 9);
    $default_total += add_step($item_number) + add_step($item_number, $step_number);
    $default_total += add_step(step_number: $form_kind, some_number: $step_number);
    $default_check += 2 * $item_number + 2 * $step_number + $form_kind + 3;
    $given_number = rand(-1000, 1000);
    $shifted_total += shift_number($given_number, $step_number);
    $shifted_check += $given_number + $step_number;
    $step_name = $name_number ? 'add_numbers' : 'ADD_NUMBERS';
    $default_total += $step_name(second_number: $item_number, first_number: $step_number);
    $default_check += $item_number + $step_number;
    $default_total += grow_sum($item_number);
    $default_check += 2 * BASE_NUMBER + $item_number + 4;
    // By reference: a total a function adds into, and each element of a
    // list of 100 values, in every hundredth turn.
    add_into($shared_total, $given_number);
    $counted_calls = count_calls();
    add_global($given_number);
    $side_name = rand(0, 1) ? 'north_total' : 'south_total';
    add_named($side_name, $given_number);
    $closure_total += $add_outside($given_number) + $scale_outside($given_number);
    $closure_check += $given_number + $outside_number + $given_number * $outside_number;
    $shared_check += $given_number;
    $shared_list[] = $given_number;
    if ($turn_index % 100 == 99) {
        foreach ($shared_list as &$shared_value) {
            $shared_value += $step_number;
        }
        unset($shared_value);
        $changed_total += $shared_list[0] + $shared_list[99];
        $changed_check += $shared_list[0] + $given_number + $step_number;
        $shared_list = [];
    }

    // ctype on strings of two pieces: digits, letters, both, or nothing.
    $first_piece = rand(0, 7);
    $last_piece = rand(0, 7);
    if (ctype_digit($piece_items[$first_piece] . $piece_items[$last_piece])) { $kind_total++; }
    if ($first_piece + $last_piece > 0 && $first_piece < 3 && $last_piece < 3) { $kind_check++; }
    if (ctype_alpha($piece_items[$last_piece])) { $kind_total++; }
    if ($last_piece > 4) { $kind_check++; }

    // Epic 20: functions on numbers, each result worked out again with
    // operators.
    $math_number = rand(-1000, 1000);
    $math_part = rand(1, 9);
    $math_total += intdiv($math_number, $math_part) * $math_part + $math_number % $math_part;
    $math_check += $math_number;
    $math_total += abs($math_number) + max($math_number, $math_part) + min($math_number, $math_part);
    $math_check += ($math_number < 0 ? -$math_number : $math_number) + $math_number + $math_part;
    $math_total += round($math_part / 2) + sqrt($math_part * $math_part) + hexdec(dechex($math_part));
    $math_check += ($math_part + $math_part % 2) / 2 + $math_part * 2;
    // What a value is, and a string made a number (epic 20, story 1).
    $typed_value = $math_part > 5 ? "$math_number" : $math_number;
    $math_total += (is_int($typed_value) ? 1 : 2) + intval($typed_value);
    $math_check += ($math_part > 5 ? 2 : 1) + $math_number;
    // A string formatted, and its number read again (epic 20, story 2).
    $math_total += intval(sprintf('%d of %s', $math_part, $typed_value));
    $math_check += $math_part;
    // A string searched and cut (epic 20, story 3).
    $part_text = "part=$math_part;$typed_value";
    $math_total += strpos($part_text, ';') + (int) substr($part_text, 7);
    $math_check += 6 + $math_number;
    // A string changed (epic 20, story 4).
    $math_total += (int) trim(str_replace('part=', ' ', "part=$math_part "));
    $math_check += $math_part;

    // Epic 21: functions that look into an array: a value and a key that
    // are in it, its last key and value, and the sum of its values.
    $look_list = [$math_part, $form_kind, $step_number];
    $look_total += in_array($step_number, $look_list) + array_key_exists($form_number % 3, $look_list);
    $look_total += array_key_last($look_list) + array_sum($look_list);
    $look_check += $math_part + $form_kind + $step_number + 4;

    // Epic 21: functions that build an array and that change one: a list
    // joined with another, its last two values, and one put after them and
    // taken off again.
    $joined_list = array_merge($look_list, [$math_number, $form_number]);
    $last_values = array_slice($joined_list, 3);
    $look_total += array_push($last_values, $math_part) + array_pop($last_values);
    $look_total += $last_values[0] + $last_values[1] + count($joined_list);
    $look_check += 3 + $math_part + $math_number + $form_number + 5;
}

function change_item($given_list, $new_number) {
    $given_list[0] = $new_number;
    return $given_list;
}

function add_numbers($first_number, $second_number) {
    return $first_number + $second_number;
}
function add_step(int $some_number, int $step_number = 3): int {
    return $some_number + $step_number;
}
function grow_sum($some_number, $base_number = BASE_NUMBER * 2, $number_pair = [1, 2]) {
    $number_pair[] = $some_number;
    return $some_number + $base_number + $number_pair[0] + count($number_pair);
}
function count_calls() {
    static $call_count = 0;
    return ++$call_count;
}
function add_named($total_name, $added_number) {
    global $$total_name;
    $$total_name += $added_number;
}
function add_global($added_number) {
    global $global_total;
    $global_total += $added_number;
}
function add_into(&$some_total, $added_number) {
    $some_total += $added_number;
}
function count_down($call_number) {
    if ($call_number <= 0) {
        return 0;
    }
    return $call_number + count_down($call_number - 1);
}
function take_notice($error_level, $error_text) {
    if (error_reporting() & $error_level) {
        echo $error_text, ' ';
    }
    return true;
}
?>

totals
<?php
echo $number_total;
?> <?php
echo $number_check;
?>

<?php
echo $mixed_total, ' ', $mixed_check, "\n";
echo $label_count, "\n";
echo $call_total, ' ', $call_check, "\n";
echo $name_total, ' ', $name_check, "\n";
echo $notice_total, ' ', $notice_check, "\n";
echo $form_total, ' ', $form_check, "\n";
echo $item_total, ' ', $item_check, "\n";
echo count($kept_items), " 10\n";
echo $default_total, ' ', $default_check, "\n";
echo $shared_total, ' ', $shared_check, "\n";
echo $counted_calls, ' ', $turn_index, "\n";
echo $global_total, ' ', $shared_check, "\n";
echo $north_total + $south_total, ' ', $shared_check, "\n";
echo $closure_total, ' ', $closure_check, "\n";
echo $changed_total, ' ', $changed_check, "\n";
echo $math_total, ' ', $math_check, "\n";
echo $look_total, ' ', $look_check, "\n";
echo $shifted_total, ' ', $shifted_check, "\n";
echo $kind_total, ' ', $kind_check, "\n";
echo $turn_count;
?> <?php
echo $turn_index;
