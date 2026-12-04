<?php
// `global $name` in the global scope (a file WordPress includes from
// wp-settings.php) defines the variable as null when it isn't set, with no
// warning, and leaves a set one alone.
global $missingValue;
var_dump($missingValue, isset($missingValue), array_key_exists('missingValue', $GLOBALS));
if ($missingValue) {
    echo "set\n";
} else {
    $missingValue = ['built'];
}
var_dump($missingValue);
$presentValue = 5;
global $presentValue;
var_dump($presentValue);
function readGlobalValue()
{
    global $missingValue, $laterValue;
    var_dump($missingValue, $laterValue);
    $laterValue = 'from function';
}
readGlobalValue();
var_dump($laterValue);
