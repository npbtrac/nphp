<?php
// Calls of nphp's own functions the script names, which a compiled
// program makes directly: with every kind of value, inside other
// expressions, and with a handler that takes, declines or changes what
// it is given.
function take_all($error_level, $error_text, $error_file, $error_line) {
    echo '[', $error_level, ':', $error_text, ':', $error_line, ']', "\n";
    $error_text = $error_text . ' changed';
    $error_text[0] = '#';
    return true;
}
function decline_all($error_level, $error_text) {
    echo '(declined ', $error_text, ")\n";
    return false;
}
function warn_inside($error_level, $error_text) {
    echo 'inside ', $error_text, ' ', $no_value, "\n";
    trigger_error('from the handler', E_USER_NOTICE);
}
function swap_inside($error_level, $error_text) {
    echo 'swapped by ', $error_text, "\n";
    set_error_handler('take_all');
    return true;
}
function keep_text($error_level, $error_text) {
    global_store($error_text);
    return true;
}
function global_store($kept_text) {
    echo 'kept ', $kept_text, "\n";
}
// Nothing set yet.
echo get_error_handler() === null ? 'none' : 'some', "\n";
echo restore_error_handler() ? 'restored' : 'not', "\n";
trigger_error('shown by PHP', E_USER_WARNING);
echo trigger_error('a notice') ? 'yes' : 'no', "\n";
$shared_text = 'shared text';
$old_name = set_error_handler('take_all');
echo $old_name ?? 'null', "\n";
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $made_text = 'made ' . $turn_index;
    trigger_error($made_text, E_USER_NOTICE);
    trigger_error($shared_text, E_USER_DEPRECATED);
    echo $made_text, ' ', $shared_text, "\n";
}
// Values of other types, and levels worked out.
trigger_error(12, E_USER_NOTICE);
trigger_error(1.5, E_USER_WARNING);
trigger_error(true, '1024');
trigger_error('level from text', $turn_index ? E_USER_WARNING : E_USER_NOTICE);
trigger_error($no_text ?? 'given', E_USER_NOTICE);
trigger_error('unset ' . $no_text, E_USER_NOTICE);
trigger_error('', E_USER_NOTICE);
user_error('by its other name', E_USER_NOTICE);
@trigger_error('silenced, still taken', E_USER_NOTICE);
// Levels the handler doesn't take.
echo set_error_handler('decline_all', E_USER_WARNING), "\n";
trigger_error('not for it', E_USER_NOTICE);
trigger_error('for it', E_USER_WARNING);
@trigger_error('silenced', E_USER_WARNING);
echo error_reporting(E_ALL & ~E_USER_WARNING), "\n";
trigger_error('not reported', E_USER_WARNING);
echo error_reporting(E_ALL), ' ', error_reporting(), ' ', error_reporting(null), "\n";
echo set_error_handler('decline_all', '512'), "\n";
echo set_error_handler('decline_all', 512.0), "\n";
trigger_error('for it again', E_USER_WARNING);
// A handler that gives messages, one that sets another, none.
echo set_error_handler('warn_inside'), "\n";
trigger_error('first', E_USER_WARNING);
echo set_error_handler('swap_inside'), "\n";
trigger_error('second', E_USER_WARNING);
trigger_error('third', E_USER_WARNING);
echo get_error_handler(), "\n";
echo set_error_handler(null), "\n";
trigger_error('nobody', E_USER_WARNING);
echo get_error_handler() === null ? 'none' : 'some', "\n";
set_error_handler('KEEP_text');
trigger_error('to keep', E_USER_NOTICE);
echo get_error_handler(), "\n";
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    restore_error_handler();
    echo get_error_handler() ?? 'null', ' ';
}
echo "\n";
// Inside other expressions and functions.
function count_messages($message_count) {
    $given_count = 0;
    while ($message_count > 0) {
        $given_count = $given_count + trigger_error('number ' . $message_count, E_USER_NOTICE);
        $message_count--;
    }
    return $given_count . (get_error_handler() ?? 'null');
}
set_error_handler('take_all');
echo count_messages(3), "\n";
echo 'joined ' . get_error_handler() . (restore_error_handler() ? '!' : '?') . "\n";
if (set_error_handler('take_all', E_USER_NOTICE | E_WARNING) === null && !null) { echo "first\n"; }
echo $not_there, "\n";
// Settings, read and written.
$setting_name = 'precision';
echo ini_get('precision'), ' ', ini_get($setting_name), ' ', ini_get('Precision') === false ? 'false' : 'true', "\n";
$time_name = 'max_execution_time';
echo ini_set('max_execution_time', '70'), ' ', ini_get('max_execution_time'), ' ', ini_set($time_name, 80), ' ', ini_get($time_name), "\n";
ini_restore('max_execution_time');
echo ini_get('max_execution_time'), ' ', ini_get('no_such_setting') === false ? 'false' : 'true', ' ', ini_set('no_such_setting', 1) === false ? 'false' : 'true', "\n";
echo ini_set('display_errors', 1), ' ', ini_get('display_errors'), "\n";
echo ini_parse_quantity('2K'), ' ', ini_parse_quantity('0x10'), ' ', ini_parse_quantity('1Z'), ' ', ini_parse_quantity(12), "\n";
echo set_time_limit(30) ? 'limited' : 'not', ' ', ini_get('max_execution_time'), ' ', set_time_limit('60'), ' ', ini_get('max_execution_time'), "\n";
echo memory_get_usage() > 0, memory_get_peak_usage(true) > 0, memory_reset_peak_usage() === null, "\n";
echo ini_alter('display_errors', '1'), ini_get('display_errors'), "\n";
// The same through a name worked out while running.
$own_name = 'trigger_' . 'error';
$own_name('by name', E_USER_NOTICE);
$own_name = 'get_error_handler';
echo $own_name(), ' ', call_user_func('restore_error_handler'), ' ', $own_name() ?? 'null', "\n";
echo call_user_func('ini_get', 'precision'), "\n";
// Too many values: PHP's error ends the script.
register_shutdown_function('global_store', 'the end');
restore_error_handler(1);
