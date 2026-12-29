<?php
// Functions on numbers whose values are variables that hold a number for
// certain: a compiled program reads the variables themselves, not a copy.
// What each gives is the same when a variable changes right after, when
// one is given twice, and in the loop a compiled program has twice.
function show_float($v) { return is_nan($v) ? 'nan' : (is_infinite($v) ? ($v > 0 ? 'inf' : '-inf') : "f$v"); }
function count_all($last) {
    $least = 1000;
    for ($i = 1; $i <= $last; $i++) {
        $n = $i * 37 - 90;
        $d = $i + 1;
        $h = $n / 7.5;
        echo intdiv($n, $d), ' ', max($n, $d), ' ', min($n, $d), ' ', max($n, $n), ' ', abs($n), ' ';
        echo max($n, $d, $i), ' ', min($n, 5, $d, $i), ' ', max($d, 20, $n, -3, $i), ' ';
        echo min($n, $d, $i, 9, 8, 7, 6, 5), ' ', max($n, $d, $i, 9, 8, 7, 6, 5, 4), "\n";
        echo show_float(floor($h)), ' ', show_float(ceil($h)), ' ', show_float(round($h)), ' ';
        echo show_float(sqrt($d)), ' ', show_float(hypot($n, $d)), ' ', show_float(fmod($n, $d)), ' ';
        echo show_float(fmod($h, $d)), ' ', show_float(fdiv($n, $i - $last)), ' ', show_float(hypot($h, $h)), "\n";
        // The variable changes while its call's other values are worked out.
        echo max($n, $n = $n + 1), ' ', min($n, $n = 3, $n), ' ', intdiv($d, $d = 2), ' ', max($d, $d++, $d), "\n";
        $n = max($n, $d, $i);
        $n = min($n, 40, $n);
        $least = min($least, $n, $d);
        $h = floor($h) + $h;
        $h = floor($h);
        echo $n, ' ', $d, ' ', $least, ' ', show_float($h), "\n";
    }
    return $least;
}
echo count_all(6), "\n";
$total = 0;
for ($i = -4; $i < 5; $i++) {
    $first = $i * 3;
    $second = 6 - $i;
    $total += max($first, $second, 7) - min($first, $second, -5) + intdiv($first, $second);
    echo dechex($first), ' ', decbin($second), ' ', decoct($first), ' ', dechex(255), ' ', dechex($second * 1000000007), ' ', $total, "\n";
    $text = dechex($first);
    $text = decoct($second);
    $text = decbin($second) . $text;
    $list[] = dechex($second);
    echo $text, ' ', strlen(decbin($first)), ' ', hexdec(dechex($second)), "\n";
}
foreach ($list as $part) { echo $part, ' '; }
echo "\n";
foreach ([0, 1, 7, 8, 15, 16, 255, 256, 0xFFFFFFF, 0x10000000, 0xFFFFFFFF, 0x100000000, PHP_INT_MAX, -1, PHP_INT_MIN] as $n) {
    $n = (int) $n;
    $hex_text = dechex($n);
    echo $hex_text, ' ', decoct($n), ' ', decbin($n), "\n";
}
