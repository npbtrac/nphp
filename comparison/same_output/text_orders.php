<?php
// When a function on strings reads its variables (epic 20, story 3): PHP
// has instructions for some calls, which read them once all the values are
// worked out.
function change_first()
{
    $text = 'abc';
    var_dump(strpos($text, $text = 'b'));
    $text = 'abc';
    var_dump(substr($text, 1, strlen($text = 'xy')));
    $text = 'abc';
    var_dump(str_contains($text, $text = 'zz'));
    $text = 'abc';
    var_dump(str_starts_with($text, $text = 'zz'));
    $text = 'abc';
    var_dump(strstr($text, $text = 'zz'));
    $text = 'abc';
    var_dump(strpos($text, $text = 'zz', 0));
    $text = 'abc';
    var_dump(strcmp($text, $text = 'b'));
    $text = 'abc';
    var_dump(str_ends_with($text, $text = 'zz'));
    $text = 'abc';
    var_dump(stripos($text, $text = 'zz'));
    $text = 'abc';
    var_dump(substr_count($text, $text = 'zz'));
    $text = 'abc';
    $function_name = 'strpos';
    var_dump($function_name($text, $text = 'zz'));
}

function use_missing()
{
    var_dump(strlen($first_missing));
    var_dump(strpos($second_missing, $third_missing));
    var_dump(substr($fourth_missing, 1, $fifth_missing));
    var_dump(strcmp($sixth_missing, $seventh_missing));
    var_dump(ord($eighth_missing));
}

change_first();
use_missing();

set_error_handler(function ($level, $message, $file, $line) {
    echo "handler: $message on $line\n";
    return true;
});
use_missing();
var_dump(strlen(null), chr(300), ord(''), substr(null, 0, 1.0));
var_dump(str_word_count('a b', 0, 'z..a..'));
var_dump(substr_replace([[1], 'ab'], [[2]], 1));
var_dump(substr('abc', '1', 1.5));
restore_error_handler();

// Conditions, and values that aren't used.
$text = 'condition';
if (strpos($text, 'c') === 0 && !str_contains($text, 'x')) {
    echo "starts with it\n";
}
strlen($text);
substr($text, 2);
echo strlen($text) > 3 ? 'long' : 'short', "\n";
for ($place = 0; ($place = strpos($text, 'i', $place)) !== false; $place++) {
    echo $place, "\n";
}
