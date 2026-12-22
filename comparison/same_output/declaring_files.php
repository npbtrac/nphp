<?php
// Files included by a worked-out path that declare functions: once such a
// file ran, nphp frees the steps of its own code, and its functions must
// still find all they need: their constants, their warnings' places, the
// functions of the file and the files they include.
$shown_names = '';
for ($i = 1; $i < 3; $i++) {
    $part_path = __DIR__ . '/declaring_files_' . $i . '.inc';
    echo include $part_path, "\n";
}
for ($i = 1; $i < 5; $i++) {
    echo show_first_part($i), ' ', show_second_part($i), "\n";
}
echo $shown_names, ' ', function_exists('count_first_part') ? 'there' : 'missing', ' ';
echo count_first_part(5), "\n";
echo eval('return show_first_part(9) . count_first_part(3);'), "\n";
echo show_second_part(-1), "\n";
