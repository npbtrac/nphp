<?php
// INI settings: values, checks, access levels, ini_restore() and
// ini_get_all() for the settings every PHP build has.
function show($label, $value) { echo $label, ': ', var_export($value, true), "\n"; }

show('get', [ini_get('precision'), ini_get('memory_limit'), ini_get('nope'), ini_get('max_execution_time'), ini_get('register_argc_argv'), ini_get('short_open_tag'), ini_get('arg_separator.output'), ini_get('mbstring.language')]);
show('set unknown', ini_set('nope', '1'));
show('set system', [ini_set('extension_dir', '/x'), ini_get('extension_dir') !== '/x']);
show('set perdir', [ini_set('short_open_tag', '0'), ini_set('variables_order', 'GP'), ini_set('upload_max_filesize', '1M')]);
show('memory', [ini_set('memory_limit', '256M'), ini_get('memory_limit'), ini_set('memory_limit', '-1'), ini_get('memory_limit')]);
show('precision', [ini_set('precision', '-5'), ini_get('precision'), ini_set('precision', '17'), ini_get('precision'), ini_set('precision', '14')]);
show('unempty', [ini_set('include_path', ''), ini_set('arg_separator.output', ''), ini_get('arg_separator.output')]);
show('types', [ini_set('display_errors', true), ini_get('display_errors'), ini_set('display_errors', 1), ini_set('html_errors', null), ini_get('html_errors'), ini_set('default_socket_timeout', 12.5), ini_get('default_socket_timeout')]);
try {
    ini_set('precision', []);
} catch (TypeError $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
show('alter', [ini_alter('user_agent', 'nphp-test'), ini_get('user_agent')]);
show('restore', [ini_restore('user_agent'), ini_get('user_agent'), ini_restore('nope'), ini_restore('extension_dir')]);
show('quantity setting', [ini_set('max_input_time', '5Q') !== false]);
show('error_reporting', [ini_set('error_reporting', '5'), error_reporting(), ini_get('error_reporting'), error_reporting(-1), ini_get('error_reporting')]);
show('assertions', [ini_set('zend.assertions', '0'), ini_set('zend.assertions', '-1'), ini_get('zend.assertions')]);
show('syslog filter', [ini_set('syslog.filter', 'bad'), ini_set('syslog.filter', 'all'), ini_get('syslog.filter')]);
show('cr lf', [ini_set('mail.cr_lf_mode', 'bad')]);

show('all json', ini_get_all('json'));
show('all bad', ini_get_all('nope'));
show('all case', ini_get_all('PCRE'));
show('all pcre', ini_get_all('pcre', false));
$standard = ini_get_all('standard');
ksort($standard);
show('standard', $standard);
$date = ini_get_all('date');
show('date', array_keys($date));
$core = ini_get_all();
foreach (['allow_url_fopen', 'display_errors', 'error_reporting', 'html_errors', 'max_execution_time', 'memory_limit', 'output_buffering', 'precision', 'serialize_precision', 'short_open_tag', 'variables_order', 'auto_prepend_file', 'default_charset', 'zend.assertions', 'user_agent', 'session.trans_sid_tags'] as $name) {
    show($name, $core[$name] ?? 'missing');
}
$names = array_keys($core);
$sorted = $names;
usort($sorted, 'strcasecmp');
show('sorted', $names === $sorted);

show('quantity', [ini_parse_quantity('1K'), ini_parse_quantity('2m'), ini_parse_quantity(' 1g '), ini_parse_quantity('-1'), ini_parse_quantity('0x10'), ini_parse_quantity('010'), ini_parse_quantity('0b101'), ini_parse_quantity('0o17'), ini_parse_quantity('')]);
show('quantity bad', ini_parse_quantity('abc'));
show('quantity bad', ini_parse_quantity('1Q'));
show('quantity bad', ini_parse_quantity('12KB'));
show('quantity bad', ini_parse_quantity('0z1'));
show('quantity bad', ini_parse_quantity('0x'));
show('quantity bad', ini_parse_quantity("1\x01"));
show('quantity bad', ini_parse_quantity('99999999999999999999G'));

show('cfg', [get_cfg_var('precision'), get_cfg_var('include_path'), get_cfg_var('nope'), get_cfg_var('display_errors')]);
show('loaded', [php_ini_loaded_file(), php_ini_scanned_files()]);
show('include path', [set_include_path('/tmp'), get_include_path(), set_include_path(''), ini_restore('include_path'), get_include_path()]);
