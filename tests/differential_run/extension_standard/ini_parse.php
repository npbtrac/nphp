<?php
// parse_ini_string() and parse_ini_file(): the INI syntax of php.ini.
const MY_CONSTANT = 'from constant';
putenv('NPHP_INI_TEST=from env');
$source = <<<'INI'
; a comment
# not a comment in INI files
plain = hello world
quoted = "a \"quoted\" value ; with semicolon"
single = 'raw $value'
number = 42
float = 1.5
negative = -7
truthy = On
falsy = off
nothing = none
nulled = null
expression = E_ALL & ~E_DEPRECATED
bits = 1 | 2
constant = MY_CONSTANT
env = ${NPHP_INI_TEST}
fallback = ${NPHP_INI_MISSING:-default value}
joined = "x" y "z"
path = /usr/local/lib ; trailing comment
empty =
list[] = first
list[] = second
map[key] = value
map[other] = 2
5[] = numeric name
[Section One]
inside = yes
dotted.name = 1
[second]
inside = 2
INI;
foreach ([INI_SCANNER_NORMAL, INI_SCANNER_RAW, INI_SCANNER_TYPED] as $mode) {
    var_dump(parse_ini_string($source, false, $mode));
    var_dump(parse_ini_string($source, true, $mode));
}
var_dump(parse_ini_string("a = b = c"));
var_dump(parse_ini_string("[unclosed"));
var_dump(parse_ini_string("bare"));
var_dump(parse_ini_string(""));
try {
    parse_ini_string("a=1", false, 7);
} catch (ValueError $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
$file = sys_get_temp_dir() . '/nphp_ini_parse_' . getmypid() . '.ini';
file_put_contents($file, "[db]\nhost = localhost\nport = 3306\n");
var_dump(parse_ini_file($file, true, INI_SCANNER_TYPED));
unlink($file);
var_dump(@parse_ini_file($file));
