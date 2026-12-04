<?php
// Run by auto_prepend_file before the main script, in its global scope.
$prependedValue = 5;
const PREPEND_LOADED = true;

function make_prepend_trace(): int
{
    return count(debug_backtrace());
}

echo 'prepended: ', basename(__FILE__), "\n";
