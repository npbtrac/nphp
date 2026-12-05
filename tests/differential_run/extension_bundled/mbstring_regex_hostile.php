<?php
// Hostile input to the mb_ereg*() functions: deep nesting, huge repeats,
// catastrophic backtracking against the match limits, invalid text
// reached through the search API, and positions out of range.
function showCall(callable $regexCall): void
{
    try {
        var_dump($regexCall());
    } catch (Throwable $thrownError) {
        echo get_class($thrownError), ': ', $thrownError->getMessage(), "\n";
    }
}

echo "--- nesting and repeats\n";
showCall(fn () => mb_ereg(str_repeat('(', 5000) . 'a' . str_repeat(')', 5000), 'a'));
showCall(fn () => mb_ereg(str_repeat('(?:', 3000) . 'a' . str_repeat(')', 3000), 'a'));
showCall(fn () => mb_ereg(str_repeat('[', 3000), 'a'));
showCall(fn () => mb_ereg('a{100001}', 'a'));
showCall(fn () => mb_ereg('a{99999}', str_repeat('a', 10)));
showCall(fn () => mb_ereg('(?:a{1000}){1000}', 'a'));
showCall(fn () => mb_ereg('(a*)*b', str_repeat('a', 5000)));
showCall(fn () => mb_ereg('\\', 'a'));
showCall(fn () => mb_ereg('(?<=a+)b', 'aab'));
showCall(fn () => mb_ereg('\p{NoSuchProperty}', 'a'));

echo "--- match limits\n";
$backtrackPattern = '(a|aa)*c';
$backtrackSubject = str_repeat('a', 40);
showCall(fn () => mb_ereg($backtrackPattern, $backtrackSubject));
showCall(fn () => mb_ereg_replace($backtrackPattern, 'X', $backtrackSubject));
showCall(fn () => mb_split($backtrackPattern, $backtrackSubject));
showCall(fn () => mb_ereg_match($backtrackPattern, $backtrackSubject));
showCall(fn () => mb_ereg_search_init($backtrackSubject, $backtrackPattern) && mb_ereg_search());
var_dump(ini_set('mbstring.regex_retry_limit', '100'));
showCall(fn () => mb_ereg_replace('(a|b)*c', 'X', str_repeat('ab', 50)));
showCall(fn () => mb_split('(a|b)*c', str_repeat('ab', 50)));
showCall(fn () => mb_ereg_match('(a|b)*c', str_repeat('ab', 50)));
// How much match stack a pattern needs depends on the Oniguruma version
// (CI's PHP links another one than nphp bundles), so a tiny
// mbstring.regex_stack_limit isn't tried here; only setting it is.
var_dump(ini_set('mbstring.regex_retry_limit', '0'), ini_set('mbstring.regex_stack_limit', '10'));
var_dump(ini_set('mbstring.regex_stack_limit', '-1'), ini_set('mbstring.regex_retry_limit', '1K'));
showCall(fn () => mb_ereg_replace('(a|b)*c', 'X', str_repeat('ab', 50)));
ini_restore('mbstring.regex_stack_limit');
ini_restore('mbstring.regex_retry_limit');

echo "--- invalid text and positions\n";
var_dump(mb_ereg_search_init("a\xf0\x9f", '.'), mb_ereg_search_getpos());
var_dump(mb_ereg_search_setpos(0), mb_ereg_search_regs(), mb_ereg_search_regs(), mb_ereg_search_regs(), mb_ereg_search_getpos());
var_dump(mb_ereg_search_init("\xe3"), mb_ereg_search_setpos(0), mb_ereg_search_pos('.*'), mb_ereg_search_pos('$'));
showCall(fn () => mb_ereg_search_setpos(PHP_INT_MAX));
showCall(fn () => mb_ereg_search_setpos(PHP_INT_MIN));
var_dump(mb_regex_encoding('UTF-16LE'), mb_ereg_search_init("a\0b"), mb_ereg_search_setpos(1), mb_ereg_search('b'));
var_dump(mb_regex_encoding('UTF-8'));
var_dump(bin2hex(mb_ereg_replace('a', "\xe3\x81\\", 'a')), mb_ereg_replace('a', '\k<' . str_repeat('9', 30) . '>', 'a'));
var_dump(mb_ereg_replace('(a)', '\k<4294967297>', 'a'), mb_ereg_replace('(a)', '\k<99999999999999999999999>', 'a'));
var_dump(mb_split('a', 'aaa', PHP_INT_MAX), mb_split('a', 'aaa', PHP_INT_MIN), mb_split('', ''));
var_dump(mb_ereg_replace_callback('a', fn ($groupItems) => [1], 'a'));
showCall(fn () => mb_ereg(str_repeat('a', 100000), str_repeat('a', 100000)));
var_dump(strlen(mb_ereg_replace('', '-', str_repeat('ä', 1000))));
