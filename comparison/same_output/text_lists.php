<?php
// The functions that make an array of a string, a string of an array, or
// replace parts of one (epic 20, story 4).
var_dump(explode(',', 'a,b,,c'), explode(',', ''), explode(', ', 'one, two, three', 2), explode(',', 'a,b,c', -1));
var_dump(explode(',', 'a,b', -5), explode(',', 'none'), explode(',', 'none', -1), explode('ab', 'xababy', 0));
var_dump(str_split('abcdefg', 3), str_split('ab', 10), str_split(''), str_split("\0ab"));
var_dump(implode(',', []), implode(', ', [1, 2.5, true, false, null, 'x']), implode(['a', 'b']), join('-', ['k' => 1, 5 => 'z']));
var_dump(implode(',', [[1], 2]), implode('', [-7, PHP_INT_MIN, 1e100]));

$number_list = [];
for ($index = 0; $index < 50; $index++) {
    $number_list[] = $index * 7;
}
var_dump(implode(',', $number_list) === implode(',', explode(',', implode(',', $number_list))));

// Every string, or one after the other of two arrays.
var_dump(str_replace('a', 'b', 'banana'), str_replace('an', '', 'banana'), str_replace('', 'x', 'abc'), str_replace('AN', 'x', 'banana'));
var_dump(str_ireplace('AN', 'x', 'bAnanA'), str_ireplace('É', 'e', "caf\xC3\xA9"));
var_dump(str_replace(['a', 'b', 'c'], ['b', 'c'], 'abcabc'), str_replace(['a', 'n'], '-', ['k' => 'banana', 3 => 'none', 'l' => ['a']]));
var_dump(str_replace([1, 2.5], [true, null], 'v1 of 2.5'), str_replace('a', 'aa', str_repeat('ab', 40)));
var_dump(str_replace('ab', 'x', 'aababab', $replaced_count), $replaced_count);
var_dump(str_ireplace(['A', 'x'], ['x', 'y'], ['aax', 'b'], $replaced_count), $replaced_count);
function count_replaced($text)
{
    for ($round = 0; $round < 3; $round++) {
        $text = str_replace('a', 'ba', $text, $replaced_count);
        $total_count = ($total_count ?? 0) + $replaced_count;
    }
    return [$text, $total_count];
}
var_dump(count_replaced('a-a'));
var_dump(str_replace(search: 'a', replace: 'b', subject: 'aca', count: $named_count), $named_count);

// By bytes, and by the longest of several.
var_dump(strtr('banana', 'an', 'AN'), strtr('banana', 'abn', 'xy'), strtr('abc', '', 'x'), strtr('banana', ['a' => '1', 'an' => '2', 'ana' => '3']));
var_dump(strtr('The item is $price', ['$price' => 5, 'The' => 'An', 'x' => 'y']), strtr('abc', []), strtr('a1b2', [1 => 'one', 2 => 'two']));
var_dump(strtr('abc', ['' => 'x', 'a' => 'b']), strtr(str_repeat('one two ', 30), ['one' => 'two', 'two' => 'one', 'o' => '0']));

// Lines of values.
foreach (['a,b,c', '"a ""b""",c', "a, \"b\" x,c\r\n", '', ',', '"open, never closed', '"a\\"b",c', "\"two\nlines\",x", "caf\xC3\xA9,\xE9\n\xF0", ' x ,  "y"  '] as $line_text) {
    var_dump(str_getcsv($line_text, escape: '\\'), str_getcsv($line_text, ',', '"', ''), str_getcsv($line_text, ' ', "'", ''));
}
var_dump(str_getcsv('a;b', ';'));
// PHP looks at one byte more after a quote that ends the line.
foreach (["\0", "\n", "\r", 'y', ''] as $escape_text) {
    foreach (['y', "\0", "\n"] as $quote_text) {
        foreach (['y', "a,y\n", "\0yy", "a,\0", "\n\n", "y\r\n", "ya"] as $line_text) {
            echo implode('|', str_getcsv($line_text, ',', $quote_text, $escape_text)), ";\n";
        }
    }
}

// What was given stays as it was.
$kept_list = ['x', 'y'];
$other_list = $kept_list;
$joined_text = implode('+', $kept_list);
$part_list = explode('+', $joined_text);
$part_list[] = 'z';
var_dump($kept_list === $other_list, $part_list, $joined_text);

// By a name, and in eval.
$function_name = 'implode';
var_dump($function_name([1, 2], null), call_user_func('explode', ',', '1,2'), eval('return implode("|", str_split("abc"));'));
