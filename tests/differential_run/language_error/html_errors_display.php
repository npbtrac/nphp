<?php
// With html_errors on, errors are shown as HTML: a function's message is
// escaped (also for the error handler), trigger_error()'s is not, and an
// uncaught exception's is.

ini_set('html_errors', '1');
var_dump(ini_get('html_errors'));

echo $undefined_value;
file_get_contents(__DIR__ . '/missing "quoted" <dir>/file.txt');
trigger_error("user <b>text</b> & \"quotes\"", E_USER_WARNING);
trigger_error("user deprecation <i>", E_USER_DEPRECATED);

set_error_handler(function ($error_type, $error_message) {
    echo "handler: ", $error_message, "\n";
    return true;
});
file_get_contents(__DIR__ . '/missing "quoted" <dir>/file.txt');
trigger_error("handled <b>", E_USER_NOTICE);
restore_error_handler();

ini_set('html_errors', '0');
file_get_contents(__DIR__ . '/missing "quoted" <dir>/file.txt');
ini_set('html_errors', '1');

function throw_tagged_error() {
    throw new RuntimeException("boom <tag> & \"quoted\"");
}
throw_tagged_error();
