<?php
// Improvement 16.1: ini_get finds PHP's settings by halves, ini_restore of
// the time limit keeps its timer, and a handler's name is the script's
// own string. Every setting name here is looked for as PHP has it, and
// with a byte changed, missing or added. Not include_path: it is where
// each build of PHP has its own files.
function show_setting($setting_name) {
    $found_value = ini_get($setting_name);
    if ($found_value === false) {
        echo '[', $setting_name, "]: false\n";
    } else {
        echo '[', $setting_name, ']: "', $found_value, "\"\n";
    }
}
function restore_twice($setting_name) {
    ini_restore($setting_name);
    show_setting($setting_name);
    ini_restore($setting_name);
    show_setting($setting_name);
}
function show_handler($given_value) {
    if ($given_value === null) {
        echo "handler: null\n";
    } elseif ($given_value === true) {
        echo "handler: true\n";
    } else {
        echo 'handler: "', $given_value, "\"\n";
    }
}
function take_message($error_level, $error_text) {
    echo 'handled ', $error_level, ' ', $error_text, "\n";
    return true;
}
function take_other($error_level, $error_text) {
    echo 'other ', $error_level, ' ', $error_text, "\n";
    return true;
}
// The first and last lines of PHP's list, its first lines by each first
// byte, and names near them.
show_setting('SMTP');
show_setting('smtp');
show_setting('SMTp');
show_setting('SMT');
show_setting('SMTPS');
show_setting('allow_url_fopen');
show_setting('allow_url_fope');
show_setting('allow_url_fopenn');
show_setting('Allow_url_fopen');
show_setting('zlib.output_handler');
show_setting('zlib.output_compression_level');
show_setting('zlib.output_compression');
show_setting('zlib.output');
show_setting('zlib');
show_setting('zzz');
show_setting('aaa');
show_setting('a');
show_setting('z');
show_setting('');
show_setting(' html_errors');
show_setting('html_errors ');
show_setting("html_errors\t");
show_setting("html_errors\n");
show_setting('html_errors');
show_setting('html_errorss');
show_setting('html_error');
show_setting('HTML_ERRORS');
show_setting('date.timezone');
show_setting('default_charset');
show_setting('error_log');
show_setting('precision');
show_setting('serialize_precision');
show_setting('short_open_tag');
show_setting('upload_max_filesize');
show_setting('variables_order');
show_setting('xmlrpc_errors');
show_setting('opcache.enable');
show_setting('opcache.restrict_api');
show_setting('{');
show_setting('~');
show_setting("\x7f");
show_setting("\xff");
show_setting('1');
// A name that is a number, and a name joined while running.
$setting_number = 12;
show_setting($setting_number);
$name_part = 'display';
show_setting($name_part . '_errors');
// Settings nphp keeps, set and given back, each one twice.
restore_twice('display_errors');
restore_twice('error_reporting');
restore_twice('log_errors');
restore_twice('memory_limit');
restore_twice('max_execution_time');
restore_twice('precision');
ini_set('max_execution_time', '30');
show_setting('max_execution_time');
ini_restore('max_execution_time');
show_setting('max_execution_time');
set_time_limit(20);
ini_restore('max_execution_time');
set_time_limit(0);
show_setting('max_execution_time');
for ($turn_index = 0; $turn_index < 50; $turn_index++) {
    ini_alter('max_execution_time', (string) (30 + $turn_index));
    ini_restore('max_execution_time');
}
show_setting('max_execution_time');
ini_restore('html_errors');
ini_restore('no_such_setting');
ini_restore('');
show_setting('html_errors');
// Handlers: their names as given, in any case, set, read and given back.
show_handler(set_error_handler('take_message'));
show_handler(set_error_handler('TAKE_Other'));
show_handler(get_error_handler());
trigger_error('first', E_USER_NOTICE);
show_handler(restore_error_handler());
show_handler(get_error_handler());
trigger_error('second', E_USER_WARNING);
$handler_name = 'take_' . 'other';
show_handler(set_error_handler($handler_name, E_USER_WARNING));
$handler_name = 'changed';
show_handler(get_error_handler());
trigger_error('third', E_USER_NOTICE);
trigger_error('fourth', E_USER_WARNING);
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    set_error_handler('take_message');
    trigger_error('turn ' . $turn_index, E_USER_NOTICE);
    restore_error_handler();
}
show_handler(restore_error_handler());
show_handler(restore_error_handler());
show_handler(restore_error_handler());
show_handler(get_error_handler());
trigger_error('last', E_USER_NOTICE);
echo memory_get_usage() > 0 ? "memory\n" : "no memory\n";
echo memory_get_peak_usage() >= memory_get_usage() ? "peak\n" : "no peak\n";
