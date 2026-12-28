<?php
// Closures made in an included file and in code from eval, called where
// they are not made, and the other way round (epic 19, story 5).
$kept = [];
for ($turn = 0; $turn < 3; $turn++) {
    $kept[] = include 'closure_files.inc';
    echo $in_file('t');
}
foreach ($kept as $given) {
    echo $given('k');
}
echo "\n", make_in_file(5)(6), "\n";

function include_in_function($turn)
{
    $made = include 'closure_files.inc';
    return $made('f') . $in_file('g');
}
echo include_in_function('x'), include_in_function('y'), "\n";
