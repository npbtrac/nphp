<?php
// Functions that measure, compare, search and cut a string (epic 20,
// story 3): offsets below zero, past the end, and empty strings.
function show($label, $value)
{
    echo $label, ': ';
    var_dump($value);
}

function search_text($text, $piece)
{
    show("strpos '$piece'", strpos($text, $piece));
    show("stripos '$piece'", stripos($text, $piece));
    show("strrpos '$piece'", strrpos($text, $piece));
    show("strripos '$piece'", strripos($text, $piece));
    show("strstr '$piece'", strstr($text, $piece));
    show("strstr before '$piece'", strstr($text, $piece, true));
    show("strchr '$piece'", strchr($text, $piece));
    show("stristr '$piece'", stristr($text, $piece));
    show("stristr before '$piece'", stristr($text, $piece, true));
    show("strrchr '$piece'", strrchr($text, $piece));
    show("strrchr before '$piece'", strrchr($text, $piece, true));
    show("contains '$piece'", str_contains($text, $piece));
    show("starts '$piece'", str_starts_with($text, $piece));
    show("ends '$piece'", str_ends_with($text, $piece));
    if ($piece !== '') {
        show("count '$piece'", substr_count($text, $piece));
        show("strpbrk '$piece'", strpbrk($text, $piece));
    }
    show("strspn '$piece'", strspn($text, $piece));
    show("strcspn '$piece'", strcspn($text, $piece));
}

foreach (['Hello hello HELLO', '', 'aaa', "zero\0byte", '1.5'] as $text) {
    echo "--- '$text', ", strlen($text), "\n";
    foreach (['', 'hello', 'HELLO', 'l', "\0", 'a', 'aa', 'xyz', 'o h', 5, 1.5] as $piece) {
        search_text($text, $piece);
    }
}

echo "--- offsets\n";
$text = 'abcabcABC';
for ($offset = -9; $offset <= 9; $offset++) {
    show("strpos $offset", strpos($text, 'bc', $offset));
    show("stripos $offset", stripos($text, 'bc', $offset));
    show("strrpos $offset", strrpos($text, 'bc', $offset));
    show("strripos $offset", strripos($text, 'bc', $offset));
    show("substr_count $offset", substr_count($text, 'c', $offset));
    show("strpos empty $offset", strpos($text, '', $offset));
    show("strrpos empty $offset", strrpos($text, '', $offset));
}
foreach ([0, 1, 3, 9, 12, -1, -4, -9, -20, PHP_INT_MAX, PHP_INT_MIN] as $offset) {
    show("substr $offset", substr($text, $offset));
    foreach ([null, 0, 1, 5, 20, -1, -5, -20, PHP_INT_MAX, PHP_INT_MIN] as $length) {
        show("substr $offset", substr($text, $offset, $length));
        show("strspn $offset", strspn($text, 'abc', $offset, $length));
        show("strcspn $offset", strcspn($text, 'A', $offset, $length));
        show("substr_replace $offset", substr_replace($text, '--', $offset, $length));
    }
}
show('count part', substr_count($text, 'a', 1, 5));
show('count part below zero', substr_count($text, 'a', -8, -2));

echo "--- comparisons\n";
// Only the sign of what strcmp, strncmp and strcoll give is the same
// everywhere: PHP gives what the C library's memcmp does, which is another
// number on another processor.
$word_items = ['', 'a', 'A', 'b', 'abc', 'ABC', 'abd', "ab\0c", "ab\0d", 'img12', 'img10', 'IMG2', '1.5', '1.50', 'x 01', 'x 1', "\xff"];
foreach ($word_items as $first_word) {
    foreach ($word_items as $second_word) {
        echo "'$first_word' '$second_word'";
        echo ' ', strcmp($first_word, $second_word) <=> 0;
        echo ' ', strcasecmp($first_word, $second_word);
        echo ' ', strncmp($first_word, $second_word, 2) <=> 0;
        echo ' ', strncasecmp($first_word, $second_word, 2);
        echo ' ', strcoll($first_word, $second_word) <=> 0;
        echo ' ', strnatcmp($first_word, $second_word);
        echo ' ', strnatcasecmp($first_word, $second_word), "\n";
    }
}
show('part', substr_compare('Hello world', 'WORLD', 6, null, true));
show('part of three', substr_compare('Hello world', 'worms', -5, 3));
show('part of none', substr_compare('Hello', 'x', 5, 0));

echo "--- replaced\n";
$list = ['a' => 'first', 5 => 'second', 'third', 'fourth'];
show('all', substr_replace($list, '-', 1, 2));
show('each', substr_replace($list, ['A', 'B'], [0, 1, -1], [1, null, 2]));
show('numbers', substr_replace([12345, 1.5, true, null], 9, 1, 1));
show('first of', substr_replace('text', ['one', 'two'], 1, 2));
show('none of', substr_replace('text', [], 1, 2));

echo "--- words and bytes\n";
foreach (['', "Hello fri3nd, you're ok", '-a- b-c \'d\'', "caf\xe9 au lait"] as $text) {
    show('words', str_word_count($text));
    show('word list', str_word_count($text, 1));
    show('word places', str_word_count($text, 2, '0..9'));
    show('counts', count_chars($text, 1));
    show('used', count_chars($text, 3));
    show('unused', strlen(count_chars($text, 4)));
    show('all', count(count_chars($text)));
}
foreach (['a..', '..z', 'z..a', '..', 'a..c'] as $list_text) {
    show("list $list_text", str_word_count('a1 b2 c3', 0, $list_text));
}
for ($number = 0; $number < 256; $number += 5) {
    echo ord(chr($number)), ' ';
}
echo "\n";
show('byte of text', chr('65'));
show('text of number', strlen(12345) . substr(6789, '1', 2.0));
show('byte 256', chr(256));
show('byte -1', chr(-1));
show('ord of none', ord(''));
show('ord of two', ord('ab'));

echo "--- versions\n";
$version_items = ['', '1', '1.0', '1.0.0', '1.0-dev', '1.0alpha1', '1.0b2', '1.0RC1', '1.0rc1', '1.0pl1', '1.0p1', '1.0x', '1.10', '1.2', '#1', '#N#', '1..2', '5.2-1+3'];
foreach ($version_items as $first_version) {
    foreach ($version_items as $second_version) {
        echo version_compare($first_version, $second_version), ' ';
    }
    echo "\n";
}
foreach (['<', 'lt', '<=', 'le', '>', 'gt', '>=', 'ge', '==', 'eq', '!=', '<>', 'ne'] as $operator) {
    show("1.2 $operator 1.10", version_compare('1.2', '1.10', $operator));
}

echo "--- by name\n";
foreach (['strlen', 'ord', 'str_word_count'] as $function_name) {
    show($function_name, $function_name('name'));
    show($function_name, call_user_func($function_name, 'x'));
}
$shorten = substr(...);
show('closure', $shorten('closure', 1, 3));
show('named', substr(length: 2, string: 'abcdef', offset: 3));
show('named', strpos('abcabc', needle: 'c', offset: 3));
show('from eval', eval('return strrpos("a.b.c", ".") . substr("abc", -1);'));
