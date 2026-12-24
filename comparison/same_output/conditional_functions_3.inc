<?php
// Included by conditional_functions.php by a worked-out name.
if (!function_exists('triple_number')) {
    function triple_number($given_number) { return $given_number * 3; }
}
function use_helper($given_number) {
    if (!function_exists('help_number')) {
        function help_number($helped_number) { return $helped_number + 1; }
    }
    return help_number($given_number);
}
