<?php
// What is known of an array the script has just written is forgotten
// when $GLOBALS, extract() or a scope's variables can change it.
$known_list = [1, 2, 3];
$GLOBALS['known_list'] = [7, 8, 9, 10];
echo count($known_list), ' ', $known_list[0], ' ', $known_list[3], "\n";
$known_list = ['first' => 1, 'second' => 2];
$GLOBALS['known_list']['second'] = 20;
$GLOBALS['known_list']['third'] = 30;
echo count($known_list), ' ', $known_list['second'], ' ', $known_list['third'], "\n";
$known_list = [4, 5];
extract(['known_list' => ['a', 'b', 'c']]);
echo count($known_list), ' ', $known_list[2], "\n";
$known_list = [4, 5];
$key_text = 'known' . '_list';
$GLOBALS[$key_text][] = 6;
echo count($known_list), ' ', $known_list[2], "\n";
$known_list = [1, 2, 3];
unset($GLOBALS['known_list'][1]);
echo count($known_list), ' ', isset($known_list[1]) ? 'set' : 'unset', ' ', $known_list[2], "\n";
$known_list = [1, 2, 3];
$whole_number = 5;
foreach (compact('known_list', 'whole_number') as $compact_key => $compact_value) {
    echo $compact_key, ':', $compact_key === 'known_list' ? count($compact_value) : $compact_value, ' ';
}
echo "\n";
function change_global() {
    $GLOBALS['known_list'] = ['changed'];
    $GLOBALS['other_list'][] = 'added';
}
$known_list = [1, 2, 3];
$other_list = [1];
change_global();
echo count($known_list), ' ', $known_list[0], ' ', count($other_list), ' ', $other_list[1], "\n";
function fill_local() {
    $local_list = [1, 2];
    extract(['local_list' => [3, 4, 5]]);
    echo count($local_list), ' ', $local_list[2], "\n";
    $local_list = [1, 2];
    $shown_text = '';
    foreach (get_defined_vars() as $variable_name => $variable_value) {
        $shown_text .= $variable_name . ' ';
    }
    echo $shown_text, count($local_list), "\n";
    $local_list = [1];
    extract(['local_list' => 9], EXTR_PREFIX_ALL, 'new');
    echo count($local_list), ' ', $new_local_list, "\n";
}
fill_local();
$known_list = [1, 2, 3];
$GLOBALS['known_list'] = 'text now';
echo $known_list, "\n";
$known_list = [1, 2];
foreach ($GLOBALS as $global_key => $global_value) {
    if ($global_key === 'known_list') {
        echo $global_key, ' ', count($global_value), "\n";
    }
}
