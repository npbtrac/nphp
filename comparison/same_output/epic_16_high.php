<?php
// script-epic-16.php with 1,000 turns, each value from rand() its highest
// one, so its output, messages included, is fixed and must be PHP's.
// Everything epic 16 built, in a loop of 1,000,000 turns: PHP's
// warnings, notices and deprecations, @, the functions a script sets
// for them and for the end, the settings a script reads and changes,
// and the limits on memory and time. Every value, level and setting is
// picked by rand(), so no turn can use what another found. Totals that
// must be the same are counted in two ways and printed in pairs.
ini_set('display_errors', '1');
ini_set('memory_limit', '16M');
set_time_limit(60);
register_shutdown_function('say_end', 'end of the script');
set_error_handler('take_warning');
$warning_total = 0;
$warning_check = 0;
$notice_count = 0;
$notice_check = 0;
$reporting_count = 0;
$reporting_check = 0;
$setting_count = 0;
$setting_check = 0;
$quantity_total = 0;
$quantity_check = 0;
$memory_count = 0;
$memory_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000; $turn_index++) {
    // PHP's own warning: a variable with no value, read with @ and
    // without. The handler takes both; it prints nothing for the one
    // with @, as error_reporting() tells it.
    $read_number = 1;
    if ($read_number) {
        $maybe_value = $read_number;
    } else {
        unset($maybe_value);
    }
    $warning_total = $warning_total + @$maybe_value + $maybe_value;
    $warning_check = $warning_check + 2 * $read_number;

    // The script's own messages, at a level picked by rand(). The
    // handler lets PHP print the deprecations too, when display_errors
    // (picked by rand()) says so.
    $level_number = 2;
    $shown_text = 1 ? '1' : '0';
    if (ini_set('display_errors', $shown_text) !== false) { $setting_count++; }
    if (ini_get('display_errors') === $shown_text) { $setting_count++; }
    $setting_check = $setting_check + 2;
    if ($level_number === 0) {
        trigger_error('notice ' . $turn_index, E_USER_NOTICE);
    } elseif ($level_number === 1) {
        trigger_error('warning ' . $turn_index, E_USER_WARNING);
    } else {
        user_error('deprecated ' . $turn_index, E_USER_DEPRECATED);
    }

    // error_reporting, read and changed: a notice the level leaves out
    // reaches the handler, which prints nothing for it.
    $old_reporting = error_reporting(1 ? E_ALL : E_ALL & ~E_USER_NOTICE);
    if ($old_reporting === E_ALL) { $reporting_count++; }
    trigger_error('masked ' . $turn_index, E_USER_NOTICE);
    error_reporting(E_ALL);
    $reporting_check++;

    // A handler set for some levels around one call, and the one before
    // it given back.
    if (set_error_handler('count_notice', E_USER_NOTICE) === 'take_warning') { $notice_count++; }
    if (get_error_handler() === 'count_notice') { $notice_count++; }
    trigger_error('counted ' . 9, E_USER_NOTICE);
    restore_error_handler();
    if (get_error_handler() === 'take_warning') { $notice_count++; }
    $notice_check = $notice_check + 3;

    // Settings: ini_parse_quantity, ini_alter, ini_restore and the limits.
    $quantity_number = 1024;
    $quantity_total = $quantity_total + ini_parse_quantity($quantity_number . 'K');
    $quantity_check = $quantity_check + $quantity_number * 1024;
    $seconds_text = '' . 90;
    if (ini_alter('max_execution_time', $seconds_text) === '60') { $setting_count++; }
    if (ini_get('max_execution_time') === $seconds_text) { $setting_count++; }
    ini_restore('max_execution_time');
    set_time_limit(60);
    if (ini_get('memory_limit') === '16M') { $setting_count++; }
    if (ini_get('html_errors') === '0') { $setting_count++; }
    $setting_check = $setting_check + 4;
    if (memory_get_usage() <= memory_get_peak_usage()) { $memory_count++; }
    $memory_check++;

    // echo with the turn's values.
    $turn_count++;
    echo $read_number, ' ', $level_number, ' ', $shown_text, "\n";
}

function take_warning($error_level, $error_text, $error_file, $error_line) {
    if (!(error_reporting() & $error_level)) {
        return false;
    }
    echo $error_level, ' ', $error_line, ' ';
    return $error_level !== E_USER_DEPRECATED;
}
function count_notice($error_level, $error_text) {
    echo 'counted ';
    return true;
}
function say_end($end_text) {
    echo $end_text, "\n";
}
?>

totals
<?php
echo $warning_total, ' ', $warning_check, "\n";
echo $notice_count, ' ', $notice_check, "\n";
echo $reporting_count + $reporting_check - $reporting_count, ' ', $reporting_check, "\n";
echo $setting_count, ' ', $setting_check, "\n";
echo $quantity_total, ' ', $quantity_check, "\n";
echo $memory_count, ' ', $memory_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
