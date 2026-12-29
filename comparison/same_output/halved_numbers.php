<?php
// A whole number divided by a power of two, which gives a whole number or
// a float, a float divided by one, and the least and the greatest of two
// numbers of which either may be a float.
function show_one($v) {
    if (is_int($v)) { return "i$v"; }
    return is_float($v) ? (is_nan($v) ? 'nan' : 'f' . $v . ($v == 0 && 1 / fdiv(1, $v) !== 1 && fdiv(1, $v) < 0 ? '-' : '')) : "s$v";
}
function show_halves($n) {
    $n = (int) $n;
    echo show_one($n / 2), ' ', show_one($n / 4), ' ', show_one($n / 8), ' ', show_one($n / 1024), ' ', show_one($n / 1073741824), ' ', show_one($n / 1), "\n";
    $half = $n / 2;
    $part = $n / 16;
    echo show_one($half * 2), ' ', show_one($half + $part), ' ', show_one($part), ' ', $half === $part ? 'same' : 'other', "\n";
    echo show_one(min($half, $part)), ' ', show_one(max($half, $part)), ' ', show_one(min($n / 2, 3)), ' ', show_one(max(3, $n / 2)), ' ', show_one(max($n / 2, 2.5)), ' ', show_one(min(-0.5, $n / 4)), "\n";
}
foreach ([0, 1, 2, 3, 5, 6, 7, 8, 15, 16, 48, 1000, 1023, 1024, 4611686018427387905, 9007199254740993, PHP_INT_MAX] as $n) {
    show_halves($n);
    show_halves(-$n);
}
show_halves(PHP_INT_MIN);
function show_parts($f) {
    $f = (float) $f;
    echo show_one($f / 2), ' ', show_one($f / 8), ' ', show_one($f / 0.5), ' ', show_one($f / 4.0), ' ', show_one($f / -2), ' ', show_one($f / 3), ' ', show_one($f / 0.1), ' ', show_one($f / 1e300), ' ', show_one($f / 5e-324), ' ', show_one($f / 1.7976931348623157e308), "\n";
    $f /= 2;
    echo show_one($f), ' ', show_one(min($f, 1)), ' ', show_one(max($f, 1)), ' ', show_one(min(1, $f)), ' ', show_one(max(1, $f)), ' ', show_one(min($f, $f)), ' ', show_one(max($f, 0.0)), ' ', show_one(max(-0.0, $f)), ' ', show_one(min(0, $f)), "\n";
}
foreach ([0.0, -0.0, 1.0, -1.0, 2.0, 0.1, 3.7, 1e308, 5e-324, -5e-324, 1.5e-323, 2.2250738585072014e-308, INF, -INF, NAN, 9007199254740992.0] as $f) { show_parts($f); }
// The same as floats, one of them whole: the first of them.
for ($i = 1; $i < 9; $i++) {
    $left = $i / 2;
    $right = ($i + 1) / 2 - 0.5;
    echo show_one(min($left, $right)), show_one(max($left, $right)), show_one(min($right, $left)), show_one(max($right, $left)), ' ';
    $large = 9007199254740992 + $i;
    $other = 18014398509481984 / 2;
    echo show_one(min($large, $other)), show_one(max($large, $other)), show_one(max($other, $large)), ' ';
    $sum = ($sum ?? 0) + min($i / 2, ($i + 5) / 4) * 2;
    echo show_one($sum), "\n";
}
