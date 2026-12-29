<?php
// What is no variable, given to the functions that change an array: PHP's
// notice for what a call gives, and its error for any other value.
function give($list) { return $list; }
$name = 'x';
echo array_pop(give([1, 2, 3])), "\n";
echo array_shift(give([1, 2, 3])), "\n";
echo array_unshift(give([1, 2, 3]), 4), "\n";
echo array_push(give([1, 2, 3]), 4), "\n";
array_push($name . 'x', 1);
