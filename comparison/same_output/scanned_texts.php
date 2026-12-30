<?php
// sscanf (epic 20, story 2), as a list and into variables.
$scan_list = [
    ['12 apples', '%d %s'], ['12 apples', '%d %s %d'], ['', '%d'], ['', ''], ['abc', '%d'], ['abc', 'abd%s'], ['  5', '%d'], ['5', ' %d'],
    ['a:b', '%[a-z]:%[^x]'], ['a]b', '%[]a]'], ['a-b', '%[a-]'], ['z-b', '%[z-a]'], ['abc123', '%[^0-9]%d'], ['-x', '%[-x]'],
    ['12345', '%2d%3s'], ['12345', '%1d%1d%1d'], ['0x1f 077 10 0x1F 12', '%x %o %i %i %i'], ['-0x1f', '%x'], ['0xg', '%x'], ['089', '%i'], ['ff', '%X'],
    ['abc', '%c%c%n'], ['a b', '%c%c%c'], ['abcdef', '%3c|'], ['3.5e2x', '%f%s'], ['.5 5. -1.5E+3 e5', '%f %e %g %f'], ['1e', '%f%s'], ['+-1', '%f'],
    ['a b', '%2$s %1$s'], ['one two', '%s'], ['one two', '%*s %s'], ['12 34', '%*d %d'], ['50% off', '%d%% %s'], ['1,2,3', '%d,%d,%d'],
    ['-5', '%u'], ['5', '%u'], ['99999999999999999999', '%d'], ['-99999999999999999999', '%d'], ['-9999999999999999999999', '%u'], ['18446744073709551615', '%u'], ['+7', '%d'], ['999999999999999999 1', '%d %d'], ['0000000000000000000000012', '%d'],
    ["a\0b c", '%s %s'], ["tab\there", "%s\t%s"], ['10 20', '%hd %ld'], ['age: 25 name: Joe', 'age: %d name: %s'], ['2026-12-28', '%4d-%2d-%2d'], ['#ff8000', '#%2x%2x%2x'],
];
foreach ($scan_list as [$scanned_text, $format_text]) {
    echo $format_text, ' ';
    var_dump(sscanf($scanned_text, $format_text));
}
$read_count = sscanf('12 apples', '%d %s %d', $first_value, $second_value, $third_value);
var_dump($read_count, $first_value, $second_value, $third_value);
$third_value = 'old';
var_dump(sscanf('', '%d %s', $first_value, $third_value), sscanf('x', '%d %s', $first_value, $third_value), $first_value, $third_value);
sscanf('7 8', '%d %d', $made_list['a']['b'], $made_list['c']);
$number_list = [5, 6, 7];
$copied_list = $number_list;
$key_number = 1;
echo sscanf('7 8', '%d %d', $number_list[$key_number], $other_value), sscanf('1 2', '%d %d', $number_list[0], $number_list[2]);
var_dump($made_list, $number_list, $copied_list, $other_value);
function scan_pair(&$linked_value, $pair_text) {
    global $global_value;
    static $kept_value;
    $read_count = sscanf($pair_text, '%d-%d-%d', $linked_value, $global_value, $kept_value);
    return "$read_count:$global_value:$kept_value";
}
echo scan_pair($given_value, '4-5'), scan_pair($given_value, '6-7-8'), scan_pair($given_value, ''), $given_value, $global_value, "\n";
$same_text = 'abc def';
echo sscanf($same_text, '%s', $same_text), $same_text, "\n";
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    if (sscanf("$turn_index x$turn_index", '%d %s', $read_number, $read_text) === 2) { echo $read_number, $read_text, '|'; }
}
$linked_number = 5;
$other_name = &$linked_number;
sscanf('77', '%d', $other_name);
echo $linked_number, sscanf('1 2', '%d %d', $first_value, $second_value) + sscanf('3', '%d', $third_value), $first_value + $second_value + $third_value, "\n";
eval('echo sscanf("9 8", "%d %d", $eval_value, $made_list["e"]), $eval_value, $made_list["e"]; var_dump(sscanf("4 a", "%d %s"));');
function scan_in_eval() { eval('sscanf("4 5", "%d %d", $first_part, $second_part);'); return $first_part . $second_part; }
echo scan_in_eval(), sscanf(12, '%1d%d', $first_value, $second_value), $first_value, $second_value, "\n";
$scan_name = 'sscanf';
var_dump($scan_name('7 a', '%d %s'), call_user_func('sscanf', '7 a', '%d %s'), sscanf(format: '%d', string: '5'), sscanf(null, '%d'), sscanf('x', ''));
