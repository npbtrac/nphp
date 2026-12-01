<?php
namespace App\Util;
function helper() { return __FUNCTION__ . " " . __NAMESPACE__; }
echo helper(), "\n", \App\Util\helper(), "\n", namespace\helper(), "\n";
var_dump(PHP_EOL === \PHP_EOL, true, \TRUE, NULL, E_ALL, \E_ALL);
const LIMIT = 10;
echo LIMIT, \App\Util\LIMIT, namespace\LIMIT, "\n";
var_dump(count([1, 2]));
echo undefined_fn();
