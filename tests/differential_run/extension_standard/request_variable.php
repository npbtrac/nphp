<?php
// The request's variables on the command line: $argv, $argc and the
// auto-globals, in every scope.
var_dump(array_keys(get_defined_vars()));
var_dump($argc, count($argv), basename($argv[0]), $argv === $_SERVER['argv'], $argc === $_SERVER['argc']);
var_dump($_GET, $_POST, $_COOKIE, $_FILES, $_REQUEST);
foreach (['PHP_SELF', 'SCRIPT_NAME', 'SCRIPT_FILENAME', 'PATH_TRANSLATED'] as $name) {
    var_dump(basename($_SERVER[$name]));
}
var_dump($_SERVER['DOCUMENT_ROOT'], is_float($_SERVER['REQUEST_TIME_FLOAT']), is_int($_SERVER['REQUEST_TIME']));
var_dump(isset($_SERVER['PATH']), is_array($_ENV));
$serverKeys = array_keys($_SERVER);
var_dump(array_slice($serverKeys, -9));

function readServer() {
    var_dump(array_keys(get_defined_vars()));
    $_GET['from_function'] = 1;
    return basename($_SERVER['SCRIPT_NAME']);
}
var_dump(readServer(), $_GET);
$closure = function () { return count($_POST); };
$arrow = fn () => isset($_SERVER['argv']);
var_dump($closure(), $arrow());

class Reader {
    public static function readCookie() { return $_COOKIE; }
    public function readGet() { return array_keys($_GET); }
}
var_dump(Reader::readCookie(), (new Reader)->readGet());

function writeRequest() {
    $_REQUEST = ['replaced' => true];
}
writeRequest();
var_dump($_REQUEST);
var_dump(php_sapi_name(), PHP_SAPI);
