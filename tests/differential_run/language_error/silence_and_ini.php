<?php
ob_start(); echo "x"; var_dump(ob_get_flush()); 
var_dump(@ob_get_flush());
ob_start(); echo "y"; ob_flush(); echo "z"; ob_clean(); echo "w"; ob_end_flush(); echo "\n";

function f() { throw new LogicException("from f"); }
register_shutdown_function(function () { echo "after fatal\n"; });
set_error_handler(function ($no, $msg, $file, $line) { echo "H: $msg\n"; throw new RuntimeException("converted"); });
try { echo $nope; } catch (RuntimeException $e) { echo "caught ", $e->getMessage(), "\n"; }
restore_error_handler();
echo @$quiet, "done\n";
function g() { return @$inside; } g();
try { echo @f(); } catch (LogicException $e) { echo "silence kept? "; echo $undefined_after; }
ini_set('display_errors', '0');
echo $hidden;
var_dump(ini_get('display_errors'));
ini_set('display_errors', '1');
var_dump(ini_get('error_reporting'));
undefined_function_call();
