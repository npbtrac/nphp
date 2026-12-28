<?php
// A file that calls the function that included it, 3,000 deep, with loops
// and values around each include.
function count_down($left) {
    $sum = 0;
    foreach ([1, 2] as $turn) {
        if ($turn == 1) { $sum += include __DIR__ . '/deep_includes_part.inc'; }
        $sum += $turn;
    }
    return $sum . '';
}
echo count_down(3000), "\n";
$left = 2; $again = 0;
for ($i = 0; $i < 3; $i++) {
    $again .= (include 'deep_includes_part.inc') . ',' . $left . ';';
}
echo $again, "\n";
