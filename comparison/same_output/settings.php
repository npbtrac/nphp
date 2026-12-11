<?php
// Epic 16, story 4: the settings, as `php -n` has them: ini_get,
// ini_set, ini_alter, ini_restore, get_cfg_var, php_ini_loaded_file,
// php_ini_scanned_files and ini_parse_quantity, and what display_errors,
// log_errors and error_reporting do to the messages.
function show_value($label_text, $given_value) {
    if ($given_value === false) {
        echo $label_text, ": false\n";
    } elseif ($given_value === null) {
        echo $label_text, ": null\n";
    } else {
        echo $label_text, ': "', $given_value, "\"\n";
    }
}
function divide_by($given_number) {
    return 1 % $given_number;
}
show_value('display_errors', ini_get('display_errors'));
show_value('error_reporting', ini_get('error_reporting'));
show_value('log_errors', ini_get('log_errors'));
show_value('html_errors', ini_get('html_errors'));
show_value('memory_limit', ini_get('memory_limit'));
show_value('max_execution_time', ini_get('max_execution_time'));
show_value('precision', ini_get('precision'));
show_value('no such setting', ini_get('no_such_setting'));
show_value('allow_url_include', ini_get('allow_url_include'));
show_value('set display_errors', ini_set('display_errors', '1'));
show_value('set no such setting', ini_set('no_such_setting', '1'));
show_value('set allow_url_include', ini_set('allow_url_include', '1'));
show_value('set memory_limit', ini_set('memory_limit', '16M'));
show_value('memory_limit', ini_get('memory_limit'));
show_value('alter memory_limit', ini_alter('memory_limit', '32M'));
show_value('set error_reporting', ini_set('error_reporting', 'E_ALL'));
show_value('level', error_reporting());
show_value('level text', ini_get('error_reporting'));
error_reporting(30711);
show_value('level text', ini_get('error_reporting'));
show_value('restore', ini_restore('error_reporting'));
show_value('level', error_reporting());
show_value('level text', ini_get('error_reporting'));
show_value('config memory_limit', get_cfg_var('memory_limit'));
show_value('config display_errors', get_cfg_var('display_errors'));
show_value('config max_execution_time', get_cfg_var('max_execution_time'));
show_value('config file', get_cfg_var('cfg_file_path'));
show_value('loaded file', php_ini_loaded_file());
show_value('scanned files', php_ini_scanned_files());
show_value('quantity', ini_parse_quantity('128M'));
show_value('quantity', ini_parse_quantity('1G'));
show_value('quantity', ini_parse_quantity('-1'));
show_value('quantity', ini_parse_quantity(' 0x10k '));
show_value('quantity', ini_parse_quantity('0b101'));
show_value('quantity', ini_parse_quantity('010'));
show_value('quantity', ini_parse_quantity('abc'));
show_value('quantity', ini_parse_quantity('12q'));
show_value('quantity', ini_parse_quantity('0x'));
show_value('quantity', ini_parse_quantity('99999999999999999999'));
show_value('set html_errors the same', ini_set('html_errors', '0'));
show_value('set html_errors off', ini_set('html_errors', false));
show_value('display off', ini_set('display_errors', '0'));
echo $hidden_value;
show_value('display on stderr', ini_set('display_errors', 'stderr'));
echo $stderr_value;
ini_set('display_errors', '1');
ini_set('log_errors', 'on');
echo $logged_value;
ini_restore('log_errors');
echo $shown_value;
show_value('null name', ini_get(null));
eval('show_value("in eval", ini_get("memory_limit")); ini_set("display_errors", "stderr"); echo $eval_value;');
ini_restore('display_errors');
echo $restored_value;
ini_set('log_errors', 1);
divide_by(0);
