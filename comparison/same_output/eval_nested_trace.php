<?php
// Evals inside each other, with functions of the script, functions code from
// eval declares, an error handler and a file that is included between them:
// the stack trace has each call and each eval, once, in PHP's order.
function start_first($first_text) {
    return eval('$inner_text = $first_text . "!";
        return start_second($inner_text, [1, 2]);');
}
function start_second($second_text, $given_list) {
    foreach ($given_list as &$list_item) {
        eval('eval("
            start_third(\$list_item);");');
    }
}
eval('function start_third($third_number) {
    return start_fourth($third_number, 2.5);
}');
function start_fourth($fourth_number, $other_number) {
    include __DIR__ . '/eval_nested_trace_part.inc';
}
function take_warning($error_level, $error_message, $error_file, $error_line) {
    echo $error_message, "\n";
    return eval('return stop_script(null);');
}
function stop_script($last_value) {
    trigger_error("The end\4 of \"it\" in \4", E_USER_ERROR);
}
function end_script() {
    echo "ended\n";
    set_error_handler(null);
    count_down(9);
}
function count_down($left_count) {
    if ($left_count == 0) {
        return intdiv(1, $left_count);
    }
    if ($left_count % 3 == 0) {
        return eval('return count_down($left_count - 1);');
    }
    return count_down($left_count - 1);
}
register_shutdown_function('end_script');
set_error_handler('take_warning');
eval('start_first("a text that is cut");');
