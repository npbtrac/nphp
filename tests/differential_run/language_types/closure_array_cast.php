<?php
// (array) on a closure wraps it in a list, as on a scalar.
$closure_value = function ($a) { return 1; };
var_dump((array) $closure_value, count((array) $closure_value));
$bound_value = 5;
var_dump((array) fn () => $bound_value);
var_dump((array) Closure::fromCallable('strlen'));
var_dump(get_object_vars($closure_value));
