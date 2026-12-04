<?php
// log_errors with error_log naming a file: every reported error is also
// appended there ("[date] PHP Warning:  ... in file on line N"), as
// WordPress's tests read it back. Only what error_reporting reports.
$logPath = sys_get_temp_dir() . '/nphp-log-errors-' . getmypid() . '.txt';
@unlink($logPath);
ini_set('error_log', $logPath);
ini_set('log_errors', '1');
ini_set('display_errors', '0');
trigger_error('plain notice', E_USER_NOTICE);
trigger_error('plain deprecation', E_USER_DEPRECATED);
echo $undefinedVariable;
ob_start(function (string $buffer): string {
    trigger_error('inside callback', E_USER_WARNING);
    return $buffer;
});
echo "buffered\n";
ob_end_flush();
error_reporting(E_ALL & ~E_USER_NOTICE);
trigger_error('not reported', E_USER_NOTICE);
@trigger_error('silenced', E_USER_WARNING);
ini_set('display_errors', '1');
trigger_error('shown and logged', E_USER_WARNING);
ini_set('log_errors', '0');
trigger_error('shown only', E_USER_WARNING);
ini_set('log_errors', '1');
set_error_handler(function () {
    return true;
});
trigger_error('handled', E_USER_WARNING);
restore_error_handler();
echo str_replace([__FILE__, $logPath], ['FILE', 'LOG'], preg_replace('/^\[[^\]]+\] /m', '[DATE] ', file_get_contents($logPath)));
unlink($logPath);
