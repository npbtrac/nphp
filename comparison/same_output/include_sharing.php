<?php
// Functions with `&` in a file whose name is worked out, called from another
// such file, at the top of the script and in a function (epic 19).
function show($v) {
    // Only an array is more than any string.
    if ($v > 'zzzz') {
        echo '[';
        foreach ($v as $k => $i) {
            echo $k, '=>';
            show($i);
            echo ',';
        }
        echo ']';
    } else {
        echo $v ?? 'null';
    }
}
$number = rand(1, 1);
include __DIR__ . '/include_sharing_' . $number . '.inc';
include __DIR__ . '/include_sharing_' . ($number + 1) . '.inc';
put($given);
show($given);
$list = [1, 2, 3];
$second = &pick($list, 1);
$second = 'x';
show($list);
function call_inside($number) {
    $count = 1;
    $parts = ['a' => 1];
    put($count, 5);
    put($parts['a']);
    all($parts['b'], $count);
    show($parts);
    return $count;
}
echo call_inside(1), "\n";
