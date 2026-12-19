<?php
// One part of script-epic-16.php alone, in its loop of 1,000,000 turns:
// PHP's own warning, a variable with no value read with @ and without,
// taken by the handler. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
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
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // PHP's own warning: a variable with no value, read with @ and
    // without. The handler takes both; it prints nothing for the one
    // with @, as error_reporting() tells it.
    $read_number = rand(0, 1);
    if ($read_number) {
        $maybe_value = $read_number;
    } else {
        unset($maybe_value);
    }
    $warning_total = $warning_total + @$maybe_value + $maybe_value;
    $warning_check = $warning_check + 2 * $read_number;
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
