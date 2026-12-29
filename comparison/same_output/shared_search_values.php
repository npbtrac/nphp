<?php
// in_array() and array_key_exists() with a variable used with "&" that has
// no value: PHP reads it in the step that searches, warns there, and a stack
// trace of that step shows no call.
function give_list($text) { echo $text, ' '; return [1, 'a' => 2]; }

function search_unset() {
    $list = [null, 0, 'a' => 1];
    echo (int) in_array($none, $list), "\n";
    echo (int) in_array($none, $list, true), "\n";
    echo (int) array_key_exists($none, $list), "\n";
    echo (int) in_array($none, give_list('first')), "\n";
    echo (int) array_key_exists($none, give_list('second')), "\n";
    echo (int) in_array($plain, $list, $none), "\n";
    $other = &$none;
    $none = 'a';
    echo (int) array_key_exists($other, $list), "\n";
    $none = null;
    echo (int) array_key_exists($other, $list), "\n";
    unset($none);
    echo (int) array_key_exists($none, $list), "\n";
}
search_unset();

function search_changed() {
    $number = 3;
    $other = &$number;
    echo (int) in_array($number, [$number = 6]);
    echo (int) in_array($other, [$number = 7, 6]);
    $key = 'a';
    $kept = &$key;
    echo (int) array_key_exists($key, [($key = 'b') => 1]);
    echo max($number, $number = 9), min($number, $number = 2), "\n";
}
search_changed();

function search_kept() {
    static $kept;
    global $made;
    echo (int) in_array($kept, [0]), (int) in_array($made, [0]), "\n";
    unset($kept, $made);
    echo (int) in_array($kept, [0]), (int) in_array($made, [0]), "\n";
}
search_kept();
search_kept();

function search_beside_eval() {
    eval('$found = 1;');
    echo (int) in_array($found, [1]), (int) in_array($missing, [1]), "\n";
    in_array($found, $missing);
}
search_beside_eval();
