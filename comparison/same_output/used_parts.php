<?php
// A cut string that is only cast or compared.
$path_text = '/users/' . rand(123, 123) . '/orders/07.html';
$other_text = 'users'; $kind_items = ['orders', '07.html', '', false, null, 0, 7, '7'];
for ($i = 0; $i < 3; $i++) {
    var_dump((int) substr($path_text, 7, 3), (int) substr($path_text, 18), (int) strstr($path_text, 'none'), (int) strrchr($path_text, '/'));
    var_dump((int) substr($path_text, -7, 2), (int) substr($path_text, 99), (int) substr(' 12', $i), (int) substr('99999999999999999999', $i), (int) substr('1e3x', $i), (int) substr('-15', $i));
    var_dump((int) substr('x42.html', 1), (int) substr('x42.e2', 1), (int) substr('x42.5e2', 1), (int) substr('x42.', 1), (int) substr('x42e', 1), (int) substr('x.5', 1));
    if (substr($path_text, 1, 5) === $other_text) { echo "same\n"; }
    if ($other_text !== substr($path_text, $i, 5)) { echo "other\n"; } else { echo "found\n"; }
    if (substr($path_text, 1, 5) == 'users') { echo "loose\n"; }
    if (strstr($path_text, '/orders') != 'zero') { echo "loose not\n"; }
    if (strstr($path_text, 'none') === 'x') { echo "wrong\n"; }
    if (strstr($path_text, 'none') !== 'x') { echo "right\n"; }
    if (strstr($path_text, 'none') === false) { echo "not found\n"; }
    if (strstr($path_text, 'none') == '') { echo "loose false\n"; }
    $is_same = substr(strrchr($path_text, '/'), 1) === '07.html'; var_dump($is_same);
    $is_same = stristr($path_text, 'ORDERS', true) !== '/users/123/'; var_dump($is_same);
    var_dump(strpbrk($path_text, 'o.') === 'orders/07.html', strchr($path_text, '.') == '.html');
    foreach ($kind_items as $kind_item) {
        var_dump(substr($path_text, 11, 6) === $kind_item, substr($path_text, 18, 2) == $kind_item, strstr($path_text, '?') === $kind_item, $kind_item != substr($path_text, 99));
    }
    var_dump(substr($path_text, 0, 3) === $missing_value, substr($path_text, 0, 2 + $i) === '/users/123/orders/07.html');
    $whole_number = 'a string'; $whole_number = (int) substr($path_text, 7, 1 + $i); var_dump($whole_number);
    $long_text = str_repeat_text($path_text, 5); var_dump(substr($long_text, 25) === substr($long_text, 0, -25));
    var_dump((int) substr($path_text, '7', 3.0), substr(12345, 1, 2) === '23', (int) substr(12345, 1), substr(null, 0) === '');
}
function str_repeat_text($text, $count) { $made = ''; while ($count-- > 0) { $made .= $text; } return $made; }
function cut_number($text, $start) { return (int) substr($text, $start); }
function is_kind($text, $kind) { return strrchr($text, '.') === $kind; }
for ($i = 0; $i < 20; $i++) { echo cut_number('0123456789', $i % 12), is_kind("a.$i", '.7') ? 'y' : 'n', ' '; }
