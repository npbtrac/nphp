<?php
// Included by conditional_functions.php, or its other file is.
echo name_file(), "\n";
function name_file() { return 'first file'; }
if (function_exists('name_file')) {
    function name_nested() { return name_file() . ' nested'; }
    function name_nested_loud() { echo name_nested(), "!\n"; }
}
