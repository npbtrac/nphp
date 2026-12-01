<?php
register_shutdown_function(function ($a) { echo "shutdown 1 $a\n"; }, "arg");
register_shutdown_function(function () { echo "shutdown 2 level ", ob_get_level(), "\n"; });
class D { function __destruct() { echo "dtor\n"; } }
$d = new D;
ob_start();
echo "hello";
$c = ob_get_contents();
var_dump(ob_get_level(), ob_get_length());
$got = ob_get_clean();
var_dump($got, $c, ob_get_level());
ob_start(fn($buf, $phase) => "<" . $buf . "[$phase]>");
echo "upper ";
ob_end_flush();
echo "\n";
ob_start(); echo "a"; ob_start(); echo "b"; var_dump(ob_get_level()); $inner = ob_get_clean(); $outer = ob_get_clean(); var_dump($inner, $outer);
var_dump(ob_get_clean());
var_dump(@ob_end_flush());
var_dump(ob_end_clean());
ob_start(); echo "flushed at end ";
set_exception_handler(function ($e) { echo "handled ", $e->getMessage(), "\n"; });
throw new Exception("boom");
