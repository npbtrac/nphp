<?php
// Epic 16, story 3: the functions a script sets for a warning and for
// the end of the script.
function show_warning($level_value, $message_text, $file_path, $line_number) {
    echo 'handler: ', $level_value, ' ', $message_text, ' on line ', $line_number, "\n";
    echo 'reported while it runs: ', error_reporting(), "\n";
    return $level_value != E_USER_NOTICE;
}
function take_quietly($level_value, $message_text) {
    echo 'quietly: ', $message_text, "\n";
}
function read_missing($given_value) {
    return $given_value . $missing_value;
}
function end_first($first_text, $second_text) {
    echo 'end: ', $first_text, ' ', $second_text, "\n";
    register_shutdown_function('end_last');
}
function end_last() {
    echo "last at the end\n";
    echo $missing_at_end;
}
echo "start\n";
if (set_error_handler('show_warning') === null) {
    echo "no handler before\n";
}
echo get_error_handler(), "\n";
echo read_missing('a'), "|\n";
echo @read_missing('b'), "|\n";
trigger_error('a notice the handler gives back');
trigger_error('a warning the handler takes', E_USER_WARNING);
echo set_error_handler('take_quietly', E_USER_WARNING), "\n";
trigger_error('a notice no handler takes');
trigger_error('a warning for the quiet one', E_USER_WARNING);
echo restore_error_handler(), ' ', get_error_handler(), "\n";
$given_back = trigger_error('an error the handler takes', E_USER_ERROR);
echo 'the script goes on: ', $given_back, "\n";
set_error_handler(null);
echo $missing_value, "|\n";
restore_error_handler();
restore_error_handler();
restore_error_handler();
if (get_error_handler() === null) {
    echo "no handler after\n";
}
register_shutdown_function('end_first', 'with', 'values');
eval('function from_eval($level_value, $message_text) { echo "from eval: ", $message_text, "\n"; }');
set_error_handler('from_eval');
eval('echo $missing_in_eval;');
echo "end of the script\n";
