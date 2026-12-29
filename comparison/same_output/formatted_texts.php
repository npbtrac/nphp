<?php
// sprintf, printf, vsprintf, vprintf and number_format (epic 20, story
// 2): every letter, width, padding and precision, and the ways to call
// them.
$format_list = ['%s', '%d', '%u', '%c', '%o', '%x', '%X', '%b', '%e', '%E', '%f', '%F', '%g', '%G', '%h', '%H', '%5d', '%-5d|', '%05d', '%+d', '%+05d', '%-05d|', "%'*8s", "%'*-8s|", '%8.3f', '%-8.3f|', '%08.2f', '%+.1f', '%.0f', '%.1e', '%.3g', '%.10G', '%5.1s|', '%.2s', '%10s', '%-10s|', '%.5x', '%3$s %1$s', '%1$s%1$s', '%%', '%5%|', '%-5%|', '%ld', '%lf', '% 5d', "%'010d", '%.15f', '%.20e', '%.17g', '%.40F'];
$value_list = [0, 1, -1, 42, 65, 255, PHP_INT_MAX, PHP_INT_MIN, 0.0, -0.0, 1.5, -2.35, 0.5, 2.5, 1.005, 1234567.891, 1e15, 1e20, 1e100, 1.5e-7, 0.1, NAN, INF, -INF, '', 'abc', '12abc', '3.7e2x', 'é', true, false, null];
foreach ($format_list as $format_text) {
    echo "=== $format_text\n";
    foreach ($value_list as $listed_value) { echo '[', sprintf($format_text, $listed_value, 'second', 'third'), ']'; }
    echo "\n";
}
// Formats PHP makes a string with variables in it of.
foreach ($value_list as $listed_value) {
    echo sprintf('%s', $listed_value), sprintf('%d', $listed_value), sprintf('<%s|%d>', $listed_value, $listed_value), sprintf('%d%%%s%%', $listed_value, 'x'), sprintf('100%% %s, %s and %s', $listed_value, 5, $listed_value), "\n";
}
echo sprintf('%d', '12abc'), sprintf('%d', 1.9), sprintf('%d', 1e30), sprintf('%s', 1.0), sprintf('%s%s', true, null), sprintf('plain'), sprintf('%%'), sprintf('%s', 'a%sb'), "\n";
echo sprintf('%d', []), sprintf('%d', [1]), sprintf('%s', []), sprintf('%s-%d', [], NAN), sprintf('%s %s', [1], $value_list), "\n";
$changed_number = 1;
echo sprintf('%s %s %s', $changed_number, $changed_number++, $changed_number), "\n";
echo sprintf('%d %s', $missing_value, $other_missing), "\n";
// The width and the precision among the values.
foreach (['%*d|', '%-*d|', '%.*f|', '%0*d|', '%1$*2$d|', '%.*g|', '%.*h|', '%.*H|', '%.*e|', "%'x*s|"] as $format_text) { echo sprintf($format_text, 5, 12), sprintf($format_text, 3, 7); }
echo sprintf('%.*g', -1, 0.1 + 0.2), sprintf('%.*h', -1, 1e30), sprintf('%.60f', 1.5), "\n";
// Printed.
$printed_length = printf("%s and %05.1f\n", 'text', 2.25);
echo $printed_length, printf(''), "\n";
echo vprintf("%2\$s-%1\$s\n", ['a' => 1, 'b' => 2]), vsprintf('%04d-%02d', [2026, 5]), vsprintf('none', []), "\n";
echo vsprintf('%s %s %s', [3 => 'x', 1 => 'y', 0 => 'z']), "\n";
// Ways to call them.
$format_name = 'sprintf';
echo $format_name('%s-%s', 'a', 1), $format_name(...['%d', 5]), call_user_func('sprintf', '%05d', 42), call_user_func_array('number_format', [1234.5, 1]), "\n";
echo sprintf('%s %s %s %s %s %s', 1, 2, 3, 4, 5, 6), sprintf(format: 'named'), sprintf(5), sprintf(5.5), sprintf(true), "\n";
echo @sprintf('%s', []), sprintf(null), "\n";
eval('echo sprintf("%s=%d;%05.2f", "x", "7", 1.5), number_format(1234567.891, 2), "\n"; printf("%s\n", $format_name);');
function join_values($first_value, ...$other_values) { return sprintf('%s:%d', $first_value, ...$other_values) . sprintf('%s', $first_value); }
echo join_values('a', 5), join_values(1.5, '6'), "\n";
for ($turn_index = 0; $turn_index < 50; $turn_index++) { $line_text = sprintf('%03d|%-6s|%.2f', $turn_index, 'n' . $turn_index, $turn_index / 3); echo $line_text, sprintf('%s/%d', $line_text, $turn_index), "\n"; }
$long_text = sprintf('%1000s|%-1000s|%01000d', 'a', 'b', 5);
echo $long_text, sprintf('%s%s%s', $long_text, $long_text, $long_text), sprintf('%.50f %.53e', 1 / 3, 1 / 3), "\n";
// number_format.
foreach ([0, 0.5, -0.4, -0.5, 1.5, 999.999, -1234.567, 1234567, 1234567.891, 1e15, 4503599627370497.5, 1e20, PHP_INT_MAX, PHP_INT_MIN, 1.005, '1234.5', true, NAN, INF, -INF, 0.1, 123456789012345678] as $shown_number) {
    echo number_format($shown_number);
    foreach ([0, 1, 2, 5, 20, -1, -2, -3, -19, -20] as $decimal_count) { echo ' ', number_format($shown_number, $decimal_count); }
    echo ' ', number_format($shown_number, 2, ',', '.'), ' ', number_format($shown_number, 2, '', ''), ' ', number_format($shown_number, 3, 'ab', 'cd'), ' ', number_format($shown_number, 1, null, null), "\n";
}
echo number_format(num: 1234.5, thousands_separator: ' ', decimals: 1), number_format(1e300, 2), number_format(0.1, 400), number_format(null), "\n";
set_error_handler(function ($error_level, $error_message) { echo "<$error_message>"; return true; });
printf("%s %s\n", [], $missing_value);
printf("[%.60f]\n", 1.5);
echo sprintf('%s %d', [], NAN), number_format(null), "\n";
