<?php
// `include`, `include_once`, `require` and `require_once` of a path
// worked out while the script runs, and what a file's `return` gives,
// epic 15, story 6.

// The ticket's script: the file's name is worked out.
$part_name = 'include_path';
$tax_rate = include $part_name . '_rate.inc';
echo $tax_rate, ' ', $rate_label, "\n";

// Inside a function, the file shares the function's variables.
function load_view($view_file) {
    $page_title = 'Home';
    $view_value = require $view_file;
    echo $view_value, ' ', $page_title, "\n";
}
load_view('include_path_view.inc');

// Once: by any path to the same file, and the script's own file.
$once_name = 'include_path_once.inc';
echo include_once $once_name, include_once './' . $once_name, "\n";
echo require_once 'include_path_once.inc', include_once 'include_path.php', "\n";
echo double_price(21), "\n";

// The value of `return` is a copy: the variable keeps its value.
$kept_value = 5;
$eval_value = eval('return $kept_value;');
echo $kept_value, $eval_value, "\n";

// The same file, many times.
$count_total = 0;
for ($i = 0; $i < 50; $i++) {
    $count_total = $count_total + include 'include_path_' . 'rate.inc';
}
echo $count_total, "\n";
