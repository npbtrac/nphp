<?php
// `global` and `static` in the files of a script: at a file's own level, a
// `static` variable is new each time the file runs (epic 19, story 4).
function start_file($text)
{
    static $starts = 0;
    return $text . ++$starts;
}
$outside = 'script';
$counted = 0;
for ($turn = 0; $turn < 3; $turn++) {
    include 'linked_in_files.inc';
}
echo $counted, ' ', $outside, "\n";
echo keep_in_file(), keep_in_file(), "\n";

function include_part($given)
{
    $outside = 'function';
    for ($turn = 0; $turn < 2; $turn++) {
        include 'linked_in_files.inc';
    }
    return $outside . '|' . $counted . '|' . $given;
}
echo include_part('a'), "\n";
echo include_part('b'), "\n";
echo $counted, ' ', $outside, "\n";
echo keep_in_file(), "\n";
