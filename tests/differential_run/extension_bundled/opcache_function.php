<?php
// The OPcache API on the command line, where PHP's OPcache is off
// (`opcache.enable_cli=0`): every function answers false, and the
// settings are there with their defaults.
var_dump(extension_loaded('Zend OPcache'));
var_dump(get_extension_funcs('Zend OPcache'));
var_dump(opcache_get_status());
var_dump(opcache_get_status(false));
var_dump(opcache_reset());
var_dump(opcache_invalidate(__FILE__));
var_dump(opcache_invalidate(__FILE__, true));
var_dump(opcache_invalidate('/no/such/file.php', true));
var_dump(opcache_is_script_cached(__FILE__));
var_dump(opcache_is_script_cached_in_file_cache(__FILE__));
var_dump(opcache_compile_file(__FILE__));
opcache_jit_blacklist(function () {});

foreach (['enable', 'enable_cli', 'validate_timestamps', 'revalidate_freq', 'restrict_api',
    'memory_consumption', 'max_accelerated_files', 'file_update_protection', 'jit',
    'file_cache', 'optimization_level'] as $setting_name) {
    var_dump(ini_get('opcache.' . $setting_name));
}
// A system setting can't be changed at run time; a per-directory one can.
var_dump(ini_set('opcache.memory_consumption', '64'));
var_dump(ini_set('opcache.revalidate_freq', '5'), ini_get('opcache.revalidate_freq'));
var_dump(ini_set('opcache.validate_timestamps', '0'));

var_export(opcache_get_configuration());
echo "\n";
foreach (ini_get_all('zend opcache') as $setting_name => $setting_state) {
    echo $setting_name, ' ', var_export($setting_state['global_value'], true), ' ', $setting_state['access'], "\n";
}

try {
    opcache_invalidate();
} catch (ArgumentCountError $caught_error) {
    echo $caught_error->getMessage(), "\n";
}
