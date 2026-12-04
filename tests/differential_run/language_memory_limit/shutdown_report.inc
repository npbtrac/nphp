<?php
// The fatal error isn't displayed (the size PHP's memory manager tried to
// allocate is its own): a shutdown function reports it instead.
ini_set('display_errors', '0');
register_shutdown_function(function () {
    $last_error = error_get_last();
    echo "shutdown: type ", $last_error['type'], " on line ", $last_error['line'], "\n";
    echo preg_replace('/tried to allocate \d+ bytes/', 'tried to allocate N bytes', $last_error['message']), "\n";
    echo "output buffers left: ", ob_get_level(), "\n";
});
