<?php
$old = set_error_handler(function ($no, $str, $file, $line) { echo "handler: $no $str @$line\n"; return true; });
var_dump($old);
echo $undefined;
$r = @$undefined2;
echo "rep in @: ";
set_error_handler(function ($no, $str) { echo "h2 ", error_reporting(), " $str\n"; return false; });
@$undefined3;
$x = $undefined4;
restore_error_handler();
$x = $undefined5;
restore_error_handler();
$x = $undefined6;
trigger_error("custom notice");
trigger_error("custom warning", E_USER_WARNING);
trigger_error("custom dep", E_USER_DEPRECATED);
var_dump(error_get_last());
error_clear_last();
var_dump(error_get_last());
var_dump(error_reporting(E_ALL & ~E_WARNING));
$y = [] . "";
var_dump(error_reporting());
set_error_handler(fn($n, $s) => throw new ErrorException($s, 0, $n));
error_reporting(E_ALL);
try { $z = $undef7; } catch (ErrorException $e) { echo "caught ", $e->getMessage(), " sev ", $e->getSeverity(), "\n"; }
set_error_handler(fn() => print("only warnings\n"), E_WARNING);
$z = $undef8;
echo [] , "\n";
try { trigger_error("x", 5); } catch (ValueError $e) { echo $e->getMessage(), "\n"; }
trigger_error("fatal", E_USER_ERROR);
echo "not reached\n";
