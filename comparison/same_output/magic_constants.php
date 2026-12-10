<?php
// `__FILE__`, `__DIR__` and `__LINE__`, epic 15, story 7. The paths
// depend on where the folder is, so the script compares them instead of
// printing them.

// The ticket's script: a path built from the file's folder.
$part_value = include __DIR__ . '/magic_constants_part.inc';
echo $part_value, "\n";
echo __LINE__, ' ', __line__, "\n";
if (__FILE__ === __DIR__ . '/magic_constants.php') {
    echo 'file in its folder', "\n";
}

// In an included file, its own.
function show_place() {
    return __LINE__;
}
echo show_place(), "\n";

// Inside eval: the file and line of the eval, and the line in the code.
$eval_file = eval('return __FILE__;');
if ($eval_file === __FILE__ . '(21) : eval()\'d code') {
    echo 'eval file', "\n";
}
if (eval('return __DIR__;') === __DIR__) {
    echo 'eval folder', "\n";
}
echo eval("\n\nreturn __LINE__;"), "\n";
echo "a" . __LINE__ . "
" . __LINE__, "\n";
