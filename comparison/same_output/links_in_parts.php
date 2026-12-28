<?php
// References, `global` and `static` in files whose names are worked out
// when the script runs, and beside them: in the script's own scope, in
// functions and in `eval`.
$rows = ['a', 'b'];
$file = __DIR__ . '/linked_part' . '.inc';
include $file;
$last = 'L';
$row = 'R';
echo implode_rows($rows), "\n";
for ($turn = 0; $turn < 3; $turn++) {
    include $file;
    echo implode_rows($rows), "\n";
}
function implode_rows($rows) {
    $joined = '';
    foreach ($rows as $value) {
        $joined .= $value . ' ';
    }
    return $joined;
}
function show_rows() {
    static $calls = 0;
    $rows = ['q'];
    $kept = &$rows[0];
    $file = __DIR__ . '/linked_part.inc';
    include $file;
    $kept .= ++$calls;
    echo implode_rows($rows), $calls, "\n";
}
show_rows();
show_rows();
echo $counted, "\n";
function show_names($name) {
    $made = 'before';
    $total = 1;
    $file = __DIR__ . '/linked_part_names.inc';
    echo include $file;
    echo $made, $total, "\n";
}
$total = 'T';
show_names('made');
echo $counted, $total, "\n";
$counted = 'both';
echo $total, "\n";
eval('$name = "again"; $counted = "own"; echo include __DIR__ . "/linked_part_names.inc"; echo $again, $total, $counted, "\n";');
$other = 'changed';
echo $again, "\n";
