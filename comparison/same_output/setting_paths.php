<?php
// The short ways of the functions for settings (improvement 16.2): each
// call with the values it usually takes, and those next to them that
// take the long way, which must give the same.

function show_value($shown_value)
{
    if ($shown_value === false) {
        echo "false\n";
    } elseif ($shown_value === null) {
        echo "null\n";
    } elseif ($shown_value === true) {
        echo "true\n";
    } else {
        echo '[', $shown_value, "]\n";
    }
}

function pick_name($name_index)
{
    $kept_index = $name_index % 4;
    if ($kept_index === 0) {
        return 'precision';
    } elseif ($kept_index === 1) {
        return 'log_errors';
    } elseif ($kept_index === 2) {
        return 'html_errors';
    }
    return 'no_setting_' . $name_index;
}

function pick_level($level_index)
{
    if ($level_index === 1) {
        return 2;
    } elseif ($level_index === 3) {
        return 3;
    }
    return 1;
}

function show_quantity($quantity_text)
{
    echo $quantity_text, ' ', ini_parse_quantity($quantity_text), "\n";
}

function take_warning($error_level, $error_text, $error_file, $error_line)
{
    echo 'handler ', $error_level, ' ', $error_text, ' ', $error_line, "\n";
    return true;
}

echo "ini_get\n";
show_value(ini_get('display_errors'));
show_value(ini_get('html_errors'));
show_value(ini_get('html_errors'));
show_value(ini_get('no_such_setting'));
show_value(ini_get('no_such_setting'));
show_value(ini_get('HTML_ERRORS'));
show_value(ini_get('error_reporting'));
show_value(ini_get('max_execution_time'));
show_value(ini_get('memory_limit'));
show_value(ini_get(''));
show_value(ini_get(12));
for ($name_index = 0; $name_index < 12; $name_index++) {
    show_value(ini_get(pick_name($name_index)));
}

echo "ini_set and ini_alter\n";
show_value(ini_set('display_errors', '0'));
show_value(ini_get('display_errors'));
show_value(ini_alter('display_errors', '1'));
show_value(ini_get('display_errors'));
show_value(ini_set('display_errors', '1'));
show_value(ini_set('max_execution_time', '30'));
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $seconds_text = '' . (40 + $turn_index % 3);
    show_value(ini_alter('max_execution_time', $seconds_text));
    show_value(ini_get('max_execution_time'));
    ini_restore('max_execution_time');
    show_value(ini_get('max_execution_time'));
    set_time_limit(60);
    show_value(ini_get('max_execution_time'));
}
show_value(ini_set('max_execution_time', 0));
show_value(ini_set('max_execution_time', ''));
show_value(ini_get('max_execution_time'));
show_value(ini_set('log_errors', '0'));
show_value(ini_set('no_such_setting', '1'));
show_value(ini_set('memory_limit', '64M'));
show_value(ini_get('memory_limit'));
show_value(ini_set('memory_limit', '64M'));
show_value(ini_set('html_errors', '0'));
show_value(ini_set('error_reporting', '7'));
show_value(ini_get('error_reporting'));
echo error_reporting(), "\n";

echo "ini_restore\n";
ini_restore('display_errors');
show_value(ini_get('display_errors'));
ini_restore('html_errors');
ini_restore('no_such_setting');
ini_restore('error_reporting');
show_value(ini_get('error_reporting'));
echo error_reporting(), "\n";
show_value(ini_restore('memory_limit'));
show_value(ini_get('memory_limit'));

echo "set_time_limit\n";
show_value(set_time_limit(60));
show_value(set_time_limit(60));
show_value(ini_get('max_execution_time'));
show_value(set_time_limit(0));
show_value(ini_get('max_execution_time'));
show_value(set_time_limit(-5));
show_value(ini_get('max_execution_time'));
show_value(set_time_limit('25'));
show_value(ini_get('max_execution_time'));
set_time_limit(0);

echo "error_reporting\n";
echo error_reporting(E_ALL & ~E_NOTICE), "\n";
echo error_reporting(E_ALL), "\n";
echo error_reporting(E_ALL & ~E_NOTICE), "\n";
echo error_reporting(E_ALL & ~E_NOTICE), "\n";
show_value(ini_get('error_reporting'));
echo error_reporting(), "\n";
echo error_reporting(E_ALL), "\n";
show_value(ini_get('error_reporting'));
for ($level_index = 0; $level_index < 5; $level_index++) {
    echo error_reporting(pick_level($level_index)), ' ';
    show_value(ini_get('error_reporting'));
}
echo error_reporting(4294967295), "\n";
echo error_reporting(null), "\n";
echo error_reporting('8'), "\n";
echo error_reporting(E_ALL), "\n";

echo "ini_parse_quantity\n";
show_quantity('1');
show_quantity('512K');
show_quantity('512k');
show_quantity('2M');
show_quantity('3g');
show_quantity('1024');
show_quantity('8796093022207K');
show_quantity('8796093022208K');
show_quantity('999999999999999999');
show_quantity('0');
show_quantity('01');
show_quantity('0x10');
show_quantity('-1');
show_quantity('+5K');
show_quantity(' 7K');
show_quantity('12KB');
show_quantity('1.5M');
show_quantity('K');
show_quantity('');
echo ini_parse_quantity(2048), "\n";

echo "memory_get_usage\n";
show_value(memory_get_usage() > 0);
show_value(memory_get_usage() <= memory_get_peak_usage());
show_value(memory_get_usage(true) <= memory_get_peak_usage(true));

echo "a warning a handler takes, twice\n";
set_error_handler('take_warning');
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    echo $missing_value;
    echo $other_missing;
}
restore_error_handler();
echo "end\n";
