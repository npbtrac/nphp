<?php
// Epic 33: the short ways of `trigger_error`, the error handler and the
// functions for settings: messages inside a handler, a handler that
// declines, levels left out, closures, values the short ways don't take,
// and the strings the settings give.
function show_message($error_level, $error_text, $error_file, $error_line) {
    echo "[$error_level: $error_text at $error_line]";
    if ($error_text === 'nested') {
        $inner_result = trigger_error('inside', E_USER_WARNING);
        echo var_export($inner_result, true);
    }
    if ($error_text === 'swap') { set_error_handler('decline_message'); }
    if ($error_text === 'restore') { restore_error_handler(); }
    return $error_text !== 'declined';
}
function decline_message($error_level) {
    echo "<$error_level>";
    return false;
}
function short_message() { echo '{', func_num_args(), '}'; }
function raise_message(string $given_text, $given_level = E_USER_NOTICE) {
    return trigger_error($given_text, $given_level) ? 'raised' : 'not raised';
}
echo var_export(trigger_error('no handler'), true), "\n";
echo var_export(@trigger_error('hidden', E_USER_WARNING), true), "\n";
echo var_export(set_error_handler('show_message'), true), "\n";
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $message_text = 'text ' . $turn_index;
    echo raise_message($message_text), raise_message('declined', E_USER_WARNING), "\n";
    echo raise_message('nested', E_USER_DEPRECATED), user_error("a\0b\xff"), "\n";
    $message_text = trigger_error($message_text . $message_text);
    echo var_export($message_text, true), trigger_error(12.5), trigger_error('', 1024), "\n";
    $old_level = error_reporting(E_ALL & ~E_USER_NOTICE);
    echo $old_level, raise_message('left out'), raise_message('declined'), ini_get('error_reporting'), "\n";
    echo error_reporting(E_ALL), error_reporting(), ini_get('error_reporting'), "\n";
    set_error_handler('decline_message', E_USER_WARNING);
    echo raise_message('not for it'), raise_message('for it', E_USER_WARNING), "\n";
    restore_error_handler();
    set_error_handler(function ($error_level, $error_text) use ($turn_index) {
        echo "(closure $turn_index $error_text)";
        return $turn_index > 0;
    });
    echo raise_message('to a closure'), $missing_value ?? 'none', @$missing_value, $missing_value, "\n";
    restore_error_handler();
    set_error_handler('short_message');
    echo raise_message('short'), $other_missing, "\n";
    restore_error_handler();
}
echo raise_message('swap'), raise_message('after swap'), "\n";
restore_error_handler();
echo raise_message('restore'), var_export(get_error_handler(), true), raise_message('after restore'), "\n";
set_error_handler('show_message');
echo var_export(ini_set('display_errors', '1'), true), ini_get('display_errors'), ini_set('display_errors', '0'), "\n";
echo raise_message('declined'), ini_get('display' . '_errors'), ini_alter('display_errors', '1'), ini_get('display_errors'), "\n";
echo var_export(ini_alter('no_such_setting', '1'), true), var_export(ini_get('no_such_setting'), true), "\n";
echo ini_alter('max_execution_time', '45'), ini_get('max_execution_time'), var_export(set_time_limit(30), true), ini_get('max_execution_time'), "\n";
ini_restore('max_execution_time');
echo ini_get('max_execution_time'), ini_parse_quantity('12K'), ini_parse_quantity(' 0x1fM '), "\n";
echo ini_parse_quantity('5 Q'), "\n";
echo var_export(memory_get_usage() <= memory_get_peak_usage(), true), var_export(memory_get_usage(true) >= memory_get_usage(), true), "\n";
error_reporting(4294967296 + 8);
echo ini_get('error_reporting'), $missing_again, error_reporting(E_ALL), "\n";
