<?php
$cases = ['12', ' 12 ', '0x1A', '012', '0o17', '-0', '+5', '9223372036854775808', 'abc', '', '1e3', '1.5'];
foreach ($cases as $c) {
    var_dump(filter_var($c, FILTER_VALIDATE_INT), filter_var($c, FILTER_VALIDATE_INT, FILTER_FLAG_ALLOW_HEX|FILTER_FLAG_ALLOW_OCTAL));
}
var_dump(filter_var('5', FILTER_VALIDATE_INT, ['options' => ['min_range' => 6, 'default' => 99]]));
foreach (['yes','No','off','1','','maybe',' true '] as $c) var_dump(filter_var($c, FILTER_VALIDATE_BOOL), filter_var($c, FILTER_VALIDATE_BOOL, FILTER_NULL_ON_FAILURE));
foreach (['1.5','1,000.5','1e3','-.5','abc','1.','1,00','12,345,678.9', '1e999'] as $c) var_dump(filter_var($c, FILTER_VALIDATE_FLOAT), filter_var($c, FILTER_VALIDATE_FLOAT, FILTER_FLAG_ALLOW_THOUSAND));
var_dump(filter_var('1,5', FILTER_VALIDATE_FLOAT, ['options' => ['decimal' => ',']]));
foreach (['http://example.com', 'http://ex_ample.com', 'mailto:a@b.c', 'foo', 'http://user:p@ss@x.com/', 'https://[::1]/a?b', 'http://a.com', 'ftp://x/y'] as $u) {
    var_dump(filter_var($u, FILTER_VALIDATE_URL), filter_var($u, FILTER_VALIDATE_URL, FILTER_FLAG_PATH_REQUIRED|FILTER_FLAG_QUERY_REQUIRED));
}
foreach (['a@b.com', 'bad@', 'x.y@[1.2.3.4]', '"q"@ex.com', 'ü@ex.com'] as $e) var_dump(filter_var($e, FILTER_VALIDATE_EMAIL));
foreach (['1.2.3.4','256.1.1.1','01.2.3.4','10.0.0.1','127.0.0.1','::1','2001:db8::1','fe80::1','::ffff:1.2.3.4','1::2::3','8.8.8.8','2a00:1450::1','1:2:3:4:5:6:7:8'] as $ip) {
    var_dump(filter_var($ip, FILTER_VALIDATE_IP), filter_var($ip, FILTER_VALIDATE_IP, FILTER_FLAG_NO_PRIV_RANGE|FILTER_FLAG_NO_RES_RANGE), filter_var($ip, FILTER_VALIDATE_IP, FILTER_FLAG_GLOBAL_RANGE), filter_var($ip, FILTER_VALIDATE_IP, FILTER_FLAG_IPV4));
}
foreach (['01:23:45:67:89:ab','01-23-45-67-89-AB','0123.4567.89ab','01:23:45-67:89:ab','zz:23:45:67:89:ab'] as $m) var_dump(filter_var($m, FILTER_VALIDATE_MAC));
foreach (['example.com','-a.com','a..b','a.com.', str_repeat('a',64).'.com'] as $d) var_dump(filter_var($d, FILTER_VALIDATE_DOMAIN), filter_var($d, FILTER_VALIDATE_DOMAIN, FILTER_FLAG_HOSTNAME));
var_dump(filter_var('abc', FILTER_VALIDATE_REGEXP, ['options' => ['regexp' => '/^a/']]));
$s = "<b>Hi</b> & 'q' \"x\" \x01\x80`";
foreach ([FILTER_UNSAFE_RAW, FILTER_SANITIZE_ENCODED, FILTER_SANITIZE_SPECIAL_CHARS, FILTER_SANITIZE_FULL_SPECIAL_CHARS, FILTER_SANITIZE_EMAIL, FILTER_SANITIZE_URL, FILTER_SANITIZE_NUMBER_INT, FILTER_SANITIZE_ADD_SLASHES] as $f) var_dump(filter_var($s, $f));
var_dump(filter_var($s, FILTER_UNSAFE_RAW, FILTER_FLAG_STRIP_LOW|FILTER_FLAG_STRIP_HIGH|FILTER_FLAG_ENCODE_AMP));
var_dump(filter_var('1,234.5e3x', FILTER_SANITIZE_NUMBER_FLOAT, FILTER_FLAG_ALLOW_FRACTION|FILTER_FLAG_ALLOW_THOUSAND|FILTER_FLAG_ALLOW_SCIENTIFIC));
var_dump(filter_var('abc', FILTER_CALLBACK, ['options' => 'strtoupper']));
var_dump(filter_var(['1','x',['2']], FILTER_VALIDATE_INT, FILTER_REQUIRE_ARRAY));
var_dump(filter_var('1', FILTER_VALIDATE_INT, FILTER_FORCE_ARRAY));
var_dump(filter_var(['1'], FILTER_VALIDATE_INT));
var_dump(filter_var('1', FILTER_VALIDATE_INT, FILTER_REQUIRE_ARRAY));
var_dump(filter_var('x', 9999));
var_dump(filter_var_array(['a' => '1', 'b' => 'x', 'c' => ['1']], ['a' => FILTER_VALIDATE_INT, 'b' => ['filter' => FILTER_VALIDATE_INT, 'flags' => FILTER_NULL_ON_FAILURE], 'd' => FILTER_DEFAULT]));
var_dump(filter_var_array(['a' => '1', 'b' => 'x'], FILTER_VALIDATE_INT));
var_dump(filter_list(), filter_id('int'), filter_id('nope'), filter_has_var(INPUT_GET, 'x'), filter_input(INPUT_GET, 'x'), filter_input_array(INPUT_GET));
try { filter_var('x', FILTER_VALIDATE_INT, FILTER_THROW_ON_FAILURE); } catch (Throwable $e) { echo get_class($e), ': ', $e->getMessage(), "\n"; }
try { filter_var('x', FILTER_VALIDATE_INT, FILTER_THROW_ON_FAILURE|FILTER_NULL_ON_FAILURE); } catch (Throwable $e) { echo get_class($e), ': ', $e->getMessage(), "\n"; }
try { filter_var(new stdClass, FILTER_VALIDATE_INT, FILTER_THROW_ON_FAILURE); } catch (Throwable $e) { echo get_class($e), ': ', $e->getMessage(), "\n"; }
var_dump(filter_var(new stdClass, FILTER_DEFAULT));
