<?php
// The same files, included many times by paths worked out while the
// script runs: the kept code must do all it did the first time.
$level = 0;
$list_text = '';
$start_text = 'included_again_';
function include_in_function($file_path, $number)
{
    $own_text = 'own' . $number;
    for ($turn = 0; $turn < 3; $turn++) {
        $given = include $file_path;
        echo $given, ' ', $own_text, ' ', isset($made) ? $made : 'none', "\n";
    }
    return $number;
}
for ($i = 0; $i < 4; $i++) {
    $file_path = __DIR__ . '/' . $start_text . 'part.inc';
    $number = $i * 1.5;
    $given = include $file_path;
    echo $given, ' ', $made, ' ', $level, "\n";
    if ($i == 1) {
        define('LATE_NAME', 'late');
        unset($made);
    }
    if ($i == 2) {
        $number = 'text';
    }
    echo include_in_function($file_path, $i), "\n";
}
// Many files' worth of scopes: each scope names the variables its own way.
for ($i = 0; $i < 30; $i++) {
    eval('$scope_' . $i . ' = ' . $i . '; $number = 1; include $file_path; echo $scope_' . $i . ', "\n";');
}
echo include_once __DIR__ . '/included_again_part.inc', "\n";
echo $list_text, "\n";
