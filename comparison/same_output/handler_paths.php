<?php
// Improvement 16.2: the short ways of set_error_handler,
// get_error_handler, restore_error_handler and trigger_error, and the
// handler's call in a few steps. Each line is PHP's.
function take_one($level_value) {
    echo 'one: ', $level_value, "\n";
    return true;
}
function take_two($level_value, $message_text) {
    echo 'two: ', $level_value, ' ', $message_text, "\n";
    return true;
}
function take_four($level_value, $message_text, $file_path, $line_number) {
    echo 'four: ', $level_value, ' ', $message_text, ' line ', $line_number, "\n";
    return true;
}
function take_three($level_value, $message_text, $file_path) {
    echo 'three: ', $message_text, "\n";
    return true;
}
function give_false($level_value, $message_text) {
    echo 'declined: ', $message_text, "\n";
    return false;
}
function count_values($level_value) {
    echo 'values: ', func_num_args(), ' ', func_get_arg(1), "\n";
    return true;
}
function set_other($level_value, $message_text) {
    echo 'sets another: ', $message_text, "\n";
    set_error_handler('take_two');
    return true;
}
function warn_inside($level_value, $message_text) {
    echo 'warns inside: ', $message_text, "\n";
    trigger_error('from inside the handler', E_USER_WARNING);
    echo $missing_inside;
    return true;
}
function keep_local($level_value) {
    $local_count = 0;
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        $local_count = $local_count + $level_value;
    }
    echo 'local: ', $local_count, "\n";
    return true;
}

echo "start\n";
var_dump_handler(get_error_handler());
// restore_error_handler with none set aside.
echo restore_error_handler() ? "restored none\n" : "no\n";
var_dump_handler(set_error_handler('take_one'));
trigger_error('to one');
var_dump_handler(set_error_handler('take_two', E_USER_WARNING | E_USER_NOTICE));
trigger_error('to two', E_USER_WARNING);
// A level the handler doesn't take: PHP prints it.
trigger_error('deprecated past two', E_USER_DEPRECATED);
var_dump_handler(set_error_handler('take_four'));
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    trigger_error('to four ' . $turn_index, E_USER_NOTICE);
}
trigger_error(42, E_USER_NOTICE);
trigger_error(1.5);
set_error_handler('take_three');
trigger_error('to three');
set_error_handler('give_false');
trigger_error('declined notice');
trigger_error('declined warning', E_USER_WARNING);
user_error('declined by user_error');
set_error_handler('count_values');
trigger_error('counted values');
set_error_handler('set_other');
trigger_error('first time');
trigger_error('second time');
var_dump_handler(get_error_handler());
set_error_handler('warn_inside');
trigger_error('outer');
set_error_handler('keep_local');
trigger_error('local frame', E_USER_NOTICE);
// A name in another case, and the same name again.
set_error_handler('TAKE_TWO');
trigger_error('upper case');
var_dump_handler(get_error_handler());
set_error_handler('Take_Two');
trigger_error('mixed case');
// Levels as a string: the long way.
set_error_handler('take_one', '1024');
trigger_error('string levels');
// A handler for no level.
set_error_handler('take_one', 0);
trigger_error('no level taken');
// No handler, a message error_reporting leaves out, then one it shows.
set_error_handler(null);
var_dump_handler(get_error_handler());
$old_level = error_reporting(E_ALL & ~E_USER_NOTICE);
trigger_error('left out');
trigger_error('shown', E_USER_WARNING);
error_reporting($old_level);
// Back through every handler set aside.
for ($turn_index = 0; $turn_index < 20; $turn_index++) {
    restore_error_handler();
}
var_dump_handler(get_error_handler());
// E_USER_ERROR to a handler that takes it, then a wrong level.
set_error_handler('take_two');
trigger_error('an error taken', E_USER_ERROR);
echo "after the error\n";
trigger_error('a wrong level', 12345);

function var_dump_handler($handler_value) {
    if ($handler_value === null) {
        echo "handler: null\n";
        return;
    }
    echo 'handler: ', $handler_value, "\n";
}
