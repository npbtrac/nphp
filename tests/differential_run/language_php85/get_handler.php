<?php
// PHP 8.5's get_error_handler() and get_exception_handler(): the
// current handler, or null, as set_*_handler() would return it.
var_dump(get_error_handler(), get_exception_handler());
$first = fn() => false;
set_error_handler($first);
var_dump(get_error_handler() === $first);
set_error_handler('strlen', E_WARNING);
var_dump(get_error_handler());
set_error_handler(null);
var_dump(get_error_handler());
restore_error_handler();
restore_error_handler();
var_dump(get_error_handler() === $first);
restore_error_handler();
var_dump(get_error_handler());
class Reporter { public function report($exception) {} }
set_exception_handler([new Reporter(), 'report']);
var_dump(get_exception_handler()[1]);
set_exception_handler(null);
var_dump(get_exception_handler());
restore_exception_handler();
var_dump(get_exception_handler()[1]);
restore_exception_handler();
var_dump(get_exception_handler());
try { get_error_handler(1); } catch (ArgumentCountError $e) { echo $e->getMessage(), "\n"; }
var_dump(function_exists('get_error_handler'), function_exists('get_exception_handler'));
