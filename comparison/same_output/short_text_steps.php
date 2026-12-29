<?php
// Short strings, which the functions on strings change, search and cut in
// a register or two: each length up to 40 bytes, with what is looked for
// at the start, in the middle, at the end and nowhere.
function show_codes($text) { return strlen($text) . '[' . str_replace(["\x80", "\xE9"], ['<80>', '<E9>'], $text) . ']'; }
$letters = 'aBcDeFgHiJkLmNoPqRsTuVwXyZ[`{@z~' . "\x80\xE9" . 'AZaz09_-';
for ($length = 0; $length <= 40; $length++) {
    $text = substr($letters, 0, $length);
    echo $length, ':', strtoupper($text) === strtoupper("$text") ? 'y' : 'n', show_codes(strtoupper($text)), ' ', show_codes(strtolower($text)), ' ', show_codes(ucfirst($text)), ' ', show_codes(lcfirst($text)), "\n";
    foreach (['a', 'Z', '~', '-', '0', "\x80", '#', '', 'gH', 'xyz', 'aBcD'] as $part) {
        echo strpos($text, $part) === false ? '-' : strpos($text, $part), str_contains($text, $part) ? 'y' : 'n', strrpos($text, $part) === false ? '-' : strrpos($text, $part), ' ';
    }
    echo "\n";
    if (trim(" $text\n") === $text) { echo 'same '; }
    if (trim("\t$text") === "$text.") { echo 'wrong '; }
    echo rtrim("$text  ") === $text ? 'r' : '-', ltrim("  $text") === $text ? 'l' : '-', "\n";
}
// One place replaced: a result of up to 8, 16 and 31 bytes, and more.
for ($before = 0; $before < 14; $before++) {
    for ($after = 0; $after < 14; $after += 3) {
        $text = substr('abcdefghijklmn', 0, $before) . '#' . substr('opqrstuvwxyzOP', 0, $after);
        foreach (['', '1', '12', '1234567', '12345678', '123456789', '12345678901234567', $text] as $new) {
            echo str_replace('#', $new, $text), ' ';
        }
        $text .= '=>';
        echo str_replace('=>', '', $text), ' ', str_replace('#', '=', $text), ' ', str_replace('=>', '->', $text), ' ', str_replace('b', '#b#', $text), ' ', str_replace('?', '!', $text), "\n";
    }
}
echo str_replace('a', 'b', 'aaaa'), ' ', str_replace('aa', 'b', 'aaaaa'), ' ', str_replace('item', 'no. ', 'item7item'), ' ', str_replace('abc', '', 'abc'), "|\n";
// Read as numbers: of every length, with signs, points, spaces and letters.
foreach (['', '-', '+', ' ', '-0', "\n"] as $sign) {
    for ($length = 0; $length <= 21; $length++) {
        $text = $sign . substr('98765432109876543210123', 0, $length);
        echo (int) $text, ' ', (float) $text, ' ';
        foreach (['.5', 'x1', 'e2', ' ', '-1', '/', ':'] as $end) { echo (int) ($text . $end), ' '; }
        for ($cut = 1; $cut < $length; $cut += 3) { $broken = $text; $broken[$cut] = $length % 2 ? ':' : '/'; echo (int) $broken, ' '; }
        echo "\n";
    }
}
for ($place = 0; $place < 12; $place++) { $text = '123456781234'; $text[$place] = "\xB1"; echo (int) $text, ' '; $text[$place] = '.'; echo (int) $text, ' ', $text + 1, ' '; }
echo "\n";
// Cut apart: pieces of every short length.
for ($length = 0; $length < 20; $length++) {
    $piece = substr($letters, 0, $length);
    foreach (explode(',', "$piece,$length,,$piece$piece") as $k => $part) { echo $k, show_codes($part), ' '; }
    foreach (explode(', ', "$piece, $length, $piece", $length % 4 - 1) as $part) { echo show_codes($part), ' '; }
    echo "\n";
}
