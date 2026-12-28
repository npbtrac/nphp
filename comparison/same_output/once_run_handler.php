<?php
// The same code when a function takes its warnings.
function on_error($level, $text, $file, $line) { echo "[$level $text  $line]\n"; return true; }
set_error_handler('on_error');
$b = $a + 1; $c = $d . 'x'; $u++; $e = '5 a' + 1; echo $b, $c, $e, "\n"; $i = include 'once_run_sum.inc'; echo $i, "\n";
