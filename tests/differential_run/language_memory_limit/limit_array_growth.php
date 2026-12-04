<?php
// An array growing in a loop until it passes memory_limit, inside a
// function: the fatal error names the line of the loop, the function's
// variables are released, and the shutdown function runs.
require __DIR__ . '/shutdown_report.inc';
ini_set('memory_limit', '4M');
register_shutdown_function(function () {
    $small_items = range(1, 1000);
    echo "count: ", count($small_items), "\n";
});
function fill_list(): array {
    $value_items = [];
    while (true) {
        $value_items[] = str_repeat('v', 100);
    }
    return $value_items;
}
fill_list();
