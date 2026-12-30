<?php
// Right after a loop's end: an array written with values worked out, and
// elements read and changed by a path of keys.
function write_list() {
    $f = 9; $a = 1; $t = 'x';
    for ($i = 1; $i < 6; $i++) { $f = ($f - 2); }
    foreach ([$a, $t] as $v) { echo $v, ' '; }
    echo $f, "\n";
}
function write_table($b) {
    $f = 9;
    for ($i = 1; $i < 6; $i++) { $f = ($f - 2); }
    $made = ['one' => $b, 'two' => $f, 3 => 'x' . $i];
    for ($i = 1; $i < 6; $i++) { $f = ($f - 2); }
    $made = ['one' => $f, 'two' => $b, 3 => 'x' . $i];
    foreach ($made as $k => $v) { echo $k, '=', $v, ' '; }
    echo "\n";
}
function read_path($a, $k) {
    $t = 0;
    for ($i = 1; $i < 6; $i++) { $t = ($t - 2); }
    $x = $a[$k][1];
    return $x + $t;
}
function change_path($a, $k) {
    $t = 0;
    for ($i = 1; $i < 6; $i++) { $t = ($t - 2); }
    $a[$k][1] = $t;
    for ($i = 1; $i < 6; $i++) { $t = ($t - 2); }
    $a[$k][0] += $t;
    for ($i = 1; $i < 6; $i++) { $t = ($t - 2); }
    unset($a[$k - 1][0]);
    foreach ($a as $r) { foreach ($r as $k => $v) { echo $k, '=', $v, ' '; } }
    echo "\n";
}
for ($turn = 0; $turn < 3; $turn++) {
    write_list();
    write_table($turn);
    echo read_path([[1, 2], [3, 4]], $turn % 2), "\n";
    change_path([[1, 2], [3, 4]], 1);
}
