<?php
// Strings that are made only to be cast or compared, lists written in a call
// of implode, and strings written over the one they replace (epic 20,
// story 4).
$values = [' 12 ', 'abc', '  ', '', '7up', "\t-3\n", 5, 2.5, null, true, '1e3', '12345678901234567890', 'ABC', ' ABC'];
$hits = 0; $sum = 0; $other = 'abc';
function count_all($values, $other) {
    $hits = 0; $sum = 0;
    foreach ($values as $k => $v) {
        $s = (string) $v;
        $sum += (int) trim($s) + (int) ltrim($s, " \t") + (int) rtrim($s) + (int) chop($s);
        $sum += (int) str_replace('1', '9', $s) + (int) str_pad($s, 6, '0', STR_PAD_LEFT) + (int) str_pad($s, 8) + (int) strtoupper($s) + (int) strtolower($s);
        if (trim($s) === '') { $hits += 1; }
        if (trim($s) === $other) { $hits += 10; }
        if (strtolower($s) === 'abc') { $hits += 100; }
        if ($other !== strtolower($s)) { $hits += 1000; }
        if (strtoupper($s) == 'ABC') { $hits += 10000; }
        if (str_replace('b', '', $s) == 'ac') { $hits += 100000; }
        $is = str_pad($s, 3, '*') === '***'; $hits += $is ? 1000000 : 0;
        echo $k, ':', trim($s) === $s ? 'y' : 'n', ' ', ltrim($s) < 'b' ? 'y' : 'n', ' ', (int) str_replace(['1', '2'], '3', $s), ' ', str_replace('a', 'b', $values) === $s ? 'y' : 'n', ' ', (int) str_replace('a', 'b', $values), ' ';
    }
    return "$hits $sum\n";
}
echo count_all($values, $other); echo count_all($values, null); echo count_all($values, 12);
for ($i = 0; $i < 200000; $i++) { $t = ' item' . ($i % 7) . "\n"; if (trim($t) === 'item3') { $hits++; } $sum += (int) str_pad("$i", 9, '0', STR_PAD_LEFT); if (str_replace('item', '', $t) === $t) { $hits++; } }
echo $hits, ' ', $sum, ' ', memory_get_usage() < 5000000 ? 'ok' : 'leak', "\n";

function f($a, $b, &$r) {
    $i = rand(5, 5); $s = 'x' . $i; $d = $i / 2; $t = $i > 3; $n = null; $f = $i > 9;
    echo implode(',', [$s, $i]), '|', implode([$s, $i, $d]), '|', implode('', [$s, 'q', 4, $n]), '|', join(' - ', [$t, $f, $n, $d]), '|';
    echo implode(', ', [$a, $b]), '|', implode(',', [$s]), '|', implode(',', []), '|', implode(',', [$r, $s]), '|', implode(',', [$i, $s, $i, $s, $i]), '|';
    echo implode(',', ['a' => $i, 'b' => $s]), '|', implode(',', [...[1, 2], $s]), '|', implode(',', [$i, [1]]), '|', implode(',', [$i, $zz, $s]), '|', implode(',', ['1', 2, "3$i"]), "\n";
    $s = implode(',', [$s, $s]); echo $s; $s .= implode('+', [$s, $i]); echo $s, "\n";
    if (implode(',', [$i, $i]) === '5,5') { echo "same\n"; }
    $l = [$i]; $l = implode('/', [$i, $l[0]]); echo $l, "\n";
}
$x = 3; f(1.5, 'z', $x); f([1], null, $x); $g = [2]; f([1], [2], $g);
for ($k = 0; $k < 5; $k++) { $h = "k$k"; $m = implode(',', [$h, $k]); $h = [1]; echo $m, ' '; echo implode(',', [$h, $k]), "\n"; }
namespace_test();
function namespace_test() { $q = 1; $w = 'a'; echo implode(', ', [$q, $w]), implode(separator: ',', array: [$q, $w]), "\n"; }

// A string over the one its variable had, which another variable may share.
function change_again($given) {
    $kept = []; $made = ''; $other = '';
    for ($i = 0; $i < 6; $i++) {
        $made = strtoupper($given . $i); if ($i === 2) { $kept[] = $made; $other = $made; }
        $made = trim($made, '0'); $made = str_replace('A', 'bb', $made); $made = str_pad($made, 8 + $i, '-');
        $shared = &$made; $shared = ucfirst(strrev($made)); unset($shared);
        echo $made, ' ', $other, ' ', implode(',', $kept), "\n";
    }
    return $made;
}
echo change_again('abca'), change_again(''), "\n";
for ($i = 0; $i < 4; $i++) { $line = str_repeat('xy', $i * 20); $copy = $line; $line = strtolower($line . 'Q'); echo strlen($copy), $line, "\n"; }
