<?php
// Epic 16, story 2: PHP's warnings, notices and deprecations, and the
// script goes on after each.
echo "start\n";
echo $missing_value, "|\n";
$null_value = null;
$null_value--;
var_info($null_value);
function var_info($given_value) {
    if ($given_value === null) {
        echo "null\n";
    }
}
echo '5 apples' + 1, "\n";
echo 7.5 % 2, "\n";
echo rand(1.5, 1.5), "\n";
$infinite = 1e308 * 10;
$not_a_number = $infinite - $infinite;
echo $not_a_number, "\n";
echo 'n:' . $not_a_number, "\n";
echo @$missing_value, "silenced\n";
echo @(1 + $missing_value), "\n";
$old_level = error_reporting(E_ALL - E_WARNING);
echo $old_level, "\n";
echo $missing_value, "no warning\n";
echo error_reporting(), "\n";
error_reporting(E_ALL);
trigger_error('a notice of my own');
trigger_error('a warning of my own', E_USER_WARNING);
user_error('a deprecation of my own', E_USER_DEPRECATED);
if (trigger_error('given back', E_USER_NOTICE)) {
    echo "true\n";
}
@trigger_error('silenced notice', E_USER_NOTICE);
function read_missing($first_value) {
    return $first_value . $missing_value;
}
echo read_missing('in a function'), "\n";
eval('echo $missing_in_eval, "eval\n";');
include 'warnings_part.inc';
// A missing file, silenced: PHP's warning names its include_path, which
// depends on how PHP was built (interpreter_mode_test checks it).
@include 'no_such_file.inc';
echo "end\n";

// A chain of written values whose first operation warns: worked out when it
// runs, once, with one warning.
echo "5 x" - 1 - 1 - 1, " ", "3 y" . (1 / 4) + 2 - 1, "\n";
if ("6 z" - 1 - 1 == 4) { echo "four\n"; }
