<?php
// What PHP reports about itself and its extensions, for the extensions
// every PHP build used by the tests has.
var_dump(PHP_VERSION === phpversion(), PHP_MAJOR_VERSION, PHP_MINOR_VERSION, PHP_VERSION_ID >= 80500, PHP_EXTRA_VERSION, PHP_OS, PHP_OS_FAMILY);
var_dump(is_file(PHP_BINARY), PHP_SAPI, zend_version() === '4.' . PHP_MINOR_VERSION . '.' . PHP_RELEASE_VERSION);
foreach (['Core', 'core', 'date', 'pcre', 'json', 'SPL', 'spl', 'Reflection', 'standard', 'random', 'hash', 'Zend', 'zend', 'nope', ''] as $name) {
    echo $name, ': ', var_export(extension_loaded($name), true), ' ', var_export(phpversion($name) === false ? false : phpversion($name) === PHP_VERSION, true), "\n";
}
var_dump(get_extension_funcs('json'));
var_dump(get_extension_funcs('nope'), get_extension_funcs('reflection'));
$loaded = get_loaded_extensions();
var_dump($loaded[0], in_array('standard', $loaded, true), in_array('SPL', $loaded, true), in_array('Reflection', $loaded, true));
var_dump(array_search('date', $loaded) < array_search('standard', $loaded));
