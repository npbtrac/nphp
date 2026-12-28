<?php
// `name(...)` and calls of such values with arguments by name
function Count_it($a = 1, $b = 2, $c = 3) { return func_num_args() . ':' . ($a + $b * 10 + $c * 100); }
function other_it($b = 5, $a = 6) { return $a . '|' . $b; }
if (rand(1, 1)) { function late_it($b = 9) { return 'L' . $b; } }
for ($i = 0; $i < 4; $i++) {
    $f = $i % 2 ? count_it(...) : 'COUNT_IT'; echo $f(b: $i), ' ', $f(c: 7, a: $i), ' ';
    $g = [count_it(...), other_it(...), 'other_it', fn($a, $b = 4) => $a - $b][$i]; echo $g(a: $i), ' ', $g(b: 2, a: $i), "\n";
    $h = late_it(...); echo $h(b: $i), count(...)([1, 2]), "\n";
}
$f = count_it(...); $k = Count_it(...); echo $f == $k ? 'same' : 'not', $f === $k ? 'same' : 'not', "\n";
function twice($f, $x) { return $f($f(b: $x)); } echo twice(other_it(...), 3), "\n";
set_error_handler(count_err(...)); function count_err($l, $m) { echo "<$m>"; return true; } echo $nope;
$f = count_it(...); echo $f(b: $f = 'x'), $f, "\n";
$q = other_it(...); echo $q(z: 1);
