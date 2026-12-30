<?php
// The usual calls of sprintf, number_format, sscanf, print_r and
// var_export (epic 20, story 2), which nphp makes by a shorter way, with
// many numbers and at the edges of that way.
mt_srand(5);
$number_list = [0, 1, -1, 9, 10, 99, 100, 999, 1000, -1000, 999999, 1000000, PHP_INT_MAX, PHP_INT_MIN, 9999999999999999, 100000000000000000];
$float_list = [0.0, -0.0, 1.5, -1.5, 0.001, 0.0015, -0.004, 1e14, 1e15, 1e16, 1e17, 1e18, 1e300, 999999999999999.0, 99999999999999.9, 4503599627370495.5, 4503599627370496.0,
    0.1 + 0.2, 1e-5, 1e-300, 2.0, 100.25, 1.05, 1.005, 4.35, 0.285, 1.955, 5.055, 0.5, 2.5, 999.995, 999.9999, INF, -INF];
for ($turn_index = 0; $turn_index < 400; $turn_index++) {
    $number_list[] = mt_rand() * mt_rand(-100000, 1000) >> mt_rand(0, 60);
    $float_list[] = mt_rand(-1000000, 1000000) / 1000;
    $float_list[] = mt_rand() / mt_rand(1, 1000);
    $float_list[] = mt_rand() * mt_rand() / 100;
}
foreach ($number_list as $some_number) {
    echo sprintf('%d|%5d|%05d|%-6d|%x|%s|%3s|%.1f|%08x', $some_number, $some_number, $some_number, $some_number, $some_number, $some_number, $some_number, $some_number, $some_number), '|';
    echo number_format($some_number), '|', number_format($some_number, 2), '|', number_format($some_number, 1, ',', '.'), '|', number_format($some_number, 0, '', ''), '|';
    echo print_r($some_number, true), '|', var_export($some_number, true), "\n";
}
foreach ($float_list as $some_float) {
    echo sprintf('%.2f|%5.1f|%-9.3f|%f|%09.2f|%.0f', $some_float, $some_float, $some_float, $some_float, $some_float, $some_float), '|';
    echo number_format($some_float, 2), '|', number_format($some_float), '|', number_format($some_float, 3, '', 'xy'), '|', number_format($some_float, 15), '|';
    echo var_export($some_float, true), '|', print_r($some_float, true), '|', (float) ($some_float . ' and more'), "\n";
}
// Strings at the edge of the room, and past it.
$long_text = 'ab';
while (strlen_of($long_text) < 256) { $long_text .= $long_text; }
function strlen_of($some_text) { $text_length = 0; while (isset($some_text[$text_length])) { $text_length++; } return $text_length; }
foreach ([480, 495, 496, 497, 511, 512, 513, 700] as $field_width) {
    $wide_text = sprintf('%' . $field_width . 's', 'x');
    echo strlen_of($wide_text), ' ', strlen_of(sprintf('%-' . $field_width . 'd|', 5)), ' ', strlen_of(print_r($wide_text, true)), ' ', strlen_of(var_export($wide_text, true)), ' ';
    echo strlen_of(sprintf('%s%s', $wide_text, 'end')), ' ', strlen_of(sprintf("%s$long_text$long_text", 1)), ' ', strlen_of(number_format(1234567, 2, $wide_text, '')), "\n";
}
echo var_export("it's", true), var_export('a\\b', true), var_export("a\0b", true), var_export('', true), print_r('', true), "\n";
// A string that is still used elsewhere is not written over.
$made_text = sprintf('%03d', 7);
$kept_text = $made_text;
$made_text = sprintf('%03d', 8);
$made_text = sprintf('%s%s', $made_text, $made_text);
$made_text = sprintf('[%5s]', $made_text);
echo $kept_text, $made_text, "\n";
try_formats('%d', '%5', '%', '%-05d', '%.', '%.5', '%5.2', '%z', '%1$s', "%'*5d", '%+d', '%05s', '%-3s', '%%', '');
function try_formats(...$format_list) {
    foreach ($format_list as $format_index => $some_format) {
        if ($format_index === 1 || $format_index === 2 || $format_index > 3 && $format_index < 8) { continue; }
        echo sprintf($some_format, -42), '|', sprintf($some_format, 42, 1), '|';
    }
    echo "\n";
}
// Fields read whole, and those that are not.
foreach (['12 ab-5', '12 ab-', '12 ab', '12 ', '12', '', ' 12 ab-5', "12\tab-5x", '-12 ab--5', '+12 ab-+5', '12 AB-5', '123456789012345678 z-1', '1234567890123456789 z-1', '- a-1', "1 a\0-1"] as $some_text) {
    $first_part = $middle_part = $last_part = 'old';
    var_dump(sscanf($some_text, '%d %[a-z]-%d'));
    echo sscanf($some_text, '%d %[a-z]-%d', $first_part, $middle_part, $last_part), ' ', $first_part, ' ', $middle_part, ' ', $last_part, ' ', sscanf($some_text, '%s', $new_part), ' ', $new_part, "\n";
}
var_dump(sscanf('1 2 3 4 5 6 7 8 9', '%d %d %d %d %d %d %d %d'), sscanf('1 2 3 4 5 6 7 8 9', '%d %d %d %d %d %d %d'));
echo sscanf('1 2 3 4 5 6 7 8', '%d %d %d %d %d %d %d', $a, $b, $c, $d, $e, $f, $g), $a, $b, $c, $d, $e, $f, $g, "\n";
echo sscanf($unknown_text ?? '5', '%d', $a), $a, "\n";
