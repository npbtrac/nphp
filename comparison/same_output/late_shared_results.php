<?php

// `late_results.php` for a variable that references, `global`, a closure
// or code from `eval` share: a step that warns gives its result after the
// warning's handler has run, as PHP does.

function show_value($shown_value)
{
    if ($shown_value === null) {
        return "null";
    }
    if ($shown_value === true || $shown_value === false) {
        return $shown_value ? "true" : "false";
    }
    if ((array) $shown_value === $shown_value) {
        $shown_text = "[";
        foreach ($shown_value as $item_key => $item_value) {
            $shown_text .= $item_key . "=>" . show_value($item_value) . ",";
        }
        return $shown_text . "]";
    }
    return "" . $shown_value;
}

function take_warning($warning_level, $warning_text)
{
    echo "<", $warning_text, " was ", show_value($GLOBALS["kept"] ?? null), ">\n";
    $GLOBALS["kept"] = 7;
    return true;
}

function show_kept($step_name)
{
    echo $step_name, ": ", show_value($GLOBALS["kept"] ?? null), "\n";
}

set_error_handler("take_warning");
$mixed_text = "5x";
$short_list = [1];
$huge_number = 1e300 * 1e300;
$half_number = 1.5;
$no_value = null;
$plain_text = "abc";
$far_place = 9;

// In functions: a global variable, types, results.
function add_globally($left_value, $list_value)
{
    global $kept;
    for ($turn_number = 0; $turn_number < 2; $turn_number++) {
        $kept = $left_value + 1;
        show_kept("global sum");
        $kept = "ab" . $list_value;
        show_kept("global join");
        $kept = $list_value[5];
        show_kept("global missing key");
        $kept = true;
        $kept--;
        show_kept("global step");
    }
}

$kept = "old";
add_globally($mixed_text, $short_list);

// A reference to the variable.
$kept = "old";
$named_too = &$kept;
$named_too = $mixed_text + 1;
show_kept("reference sum");
$named_too = "ab" . $short_list;
show_kept("reference join");
$named_too = $short_list[5];
show_kept("reference missing key");
unset($named_too);

// Code from `eval`.
for ($turn_number = 0; $turn_number < 2; $turn_number++) {
    $kept = "old";
    eval('$kept = "ab" . $short_list; show_kept("eval join");');
    eval('$kept = (int) $huge_number; show_kept("eval cast");');
    eval('$kept = $short_list[5]; show_kept("eval missing key");');
    eval('$kept = true; $kept--; show_kept("eval step");');
}

// A closure's variable, by reference.
function run_closure($list_value)
{
    $inner_value = "old";
    set_error_handler(function ($warning_level, $warning_text) use (&$inner_value) {
        echo "<", $warning_text, " was ", show_value($inner_value), ">\n";
        $inner_value = 8;
        return true;
    });
    $inner_value = "ab" . $list_value;
    echo $inner_value, "\n";
    $inner_value = $list_value[5];
    echo show_value($inner_value), "\n";
    $inner_value = "5x" + $list_value[0];
    echo $inner_value, "\n";
    restore_error_handler();
}
run_closure($short_list);
run_closure($short_list);

// A handler that warns itself, for the same variable.
$handler_depth = 0;
function warn_again($warning_level, $warning_text)
{
    global $kept, $handler_depth, $short_list;
    echo "<", $handler_depth, " ", $warning_text, " was ", show_value($kept), ">\n";
    if ($handler_depth < 1) {
        $handler_depth++;
        set_error_handler("warn_again");
        $kept = "in" . $short_list;
        $kept = $short_list[6];
        restore_error_handler();
        $handler_depth--;
    }
    return true;
}
set_error_handler("warn_again");
$kept = "old";
$kept = "ab" . $short_list;
show_kept("nested join");
$kept = $short_list[5];
show_kept("nested missing key");
restore_error_handler();
