<?php
// header(), setcookie() and http_response_code() on the command line, as
// php-src's sapi_header_op() and head.c check them; parse_str() with
// php-src's input limits.
function attempt($label, $callback) {
    try {
        var_dump($callback());
    } catch (\Throwable $e) {
        echo $label, ' ', get_class($e), ': ', $e->getMessage(), "\n";
    }
}

// The warnings are kept and shown at the end: shown at once they would
// be the output that sends the headers.
$warning_items = [];
set_error_handler(function ($error_number, $error_text) use (&$warning_items) {
    $warning_items[] = $error_text;
    return true;
});
header_register_callback(function () { echo "[first callback]"; });
header_register_callback(function () { echo "[callback]"; header('X-From-Callback: 1'); });
try {
    header_register_callback('no_such_function_here');
} catch (TypeError $callback_error) {
}
header("X-Split: a\r\nX-Injected: 1");
header("X-Nul: a\0b");
header("");
$code_items = [http_response_code(), http_response_code(404), http_response_code()];
header('Location: /next');
$code_items[] = http_response_code();
header('HTTP/1.1 500 Broken');
$code_items[] = http_response_code(201);
$code_items[] = http_response_code();
var_dump($warning_items);
$warning_items = [];
echo get_class($callback_error), ': ', $callback_error->getMessage(), "\n";
var_dump($code_items);
attempt('name nul', fn() => setrawcookie("n\0x", 'v'));
attempt('name', fn() => setcookie('a=b', 'v'));
attempt('raw', fn() => setrawcookie('r', "a b"));
attempt('path', fn() => setcookie('p', 'v', 0, "/\nX"));
attempt('domain', fn() => setcookie('d', 'v', 0, '/', 'a;b'));
attempt('year', fn() => setcookie('y', 'v', 253402300800));
attempt('partitioned', fn() => setcookie('q', 'v', ['partitioned' => true]));
attempt('numeric key', fn() => setcookie('k', 'v', [1]));
attempt('unknown key', fn() => setcookie('k', 'v', ['nope' => 1]));
attempt('argument count', fn() => setcookie('k', 'v', [], '/'));
attempt('samesite', fn() => setcookie('s', 'v', ['samesite' => "Lax\r\nX: 1"]));
attempt('fine', fn() => setcookie('ok', 'v w', ['expires' => 1, 'path' => '/', 'samesite' => 'Strict']));
var_dump(headers_list());

ini_set('max_input_nesting_level', '3');
ini_set('max_input_vars', '5');
parse_str('a[b][c][d][e]=1&f=2&g[h=3&i[j][k=4&__Host-l=5&m.n=6&o=7&p=8', $parsed_items);
var_dump($parsed_items);
ini_set('arg_separator.input', ';&');
ini_set('max_input_vars', '1000');
parse_str('a=1;b=2&;c[]=3;c[]=4&&;d', $parsed_items);
var_dump($parsed_items);
echo "after\n";
var_dump(header_register_callback(function () { echo "never"; }));
var_dump($warning_items);
