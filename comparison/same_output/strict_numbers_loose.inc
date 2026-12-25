<?php
// Included by strict_numbers.php: a file without strict_types.
function convert_loosely($number_text, $place_count) {
    return abs($number_text) + round($number_text / 7, '' . $place_count) + intdiv($number_text, '3');
}
function call_loosely($function_name, $given_value) { return $function_name($given_value); }
