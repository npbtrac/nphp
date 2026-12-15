<?php
// A small function a call copies into its caller reads a variable it is
// given where it is only when the variable surely has a value there;
// otherwise the variable warns once, at the call, as in PHP (epic 16).
function pass_one($a) { return $a; }
function pass_two($a, $b) { return $a . '/' . $b; }
function twice_read($a) { return $a . $a; }
echo pass_one($never), "|\n";
$c = 0;
if ($c) { $maybe = 1; }
echo pass_one($maybe), "|\n";
if ($c) { $both = 1; } else { $both = 2; }
echo pass_one($both), "|\n";
for ($i = 0; $i < 3; $i++) {
    echo twice_read($later), "|\n";
    $later = $i;
}
echo pass_one($later), "|\n";
while ($c < 2) { $inside = $c; $c = $c + 1; echo pass_one($inside), "|\n"; }
echo pass_one($inside), "|\n";
$x = 1;
echo pass_two($x, $x = 5), "|\n";
echo pass_two($x, $x . 'b'), "|\n";
$y = 'y';
echo pass_one($y), twice_read($y), "|\n";
function in_body($p) { $q = $p + 1; return pass_one($q) . pass_one($r); }
echo in_body(1), "|\n";
eval('$e = 3; echo pass_one($e), pass_one($f), "|\n";');
