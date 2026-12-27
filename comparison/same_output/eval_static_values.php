<?php
// A `static` of the code of `eval` itself keeps its value while a function
// that code calls runs, also when it reaches the script's variables.
function call_deep($n) { if ($n > 0) return call_deep($n - 1); return 1; }
function change_script($n) { global $k; $k++; return $GLOBALS['q'] . $n; }
$k = 1; $q = 'q'; $m = [1, 2];
eval('for ($i = 0; $i < 3; $i++) { static $a = 9; $a++; call_deep(2); $GLOBALS["q"] = $i; } echo $a, "\n";');
unset($a); $f = 'change_script';
eval('for ($i = 0; $i < 3; $i++) { static $a = 9; $a++; echo $f($a), " "; } echo $a, $k, "\n";');
unset($a);
eval('foreach ($m as &$a) { static $a = 9, $own = "s"; $c = &$GLOBALS["a"]; $c .= change_script(1); $own .= $GLOBALS["k"]; $made = $own; } echo $a, $own, $made, "\n";');
echo $a, $own, $made, $c, "\n"; unset($a, $c, $own);
eval('for ($i = 0; $i < 3; $i++) { static $list = [1]; $list[] = call_deep($i); $GLOBALS["q"] = count($list); echo $q; unset($list); } echo $q, "\n";');
eval('function keep_count() { static $n = 0; $n++; call_deep(1); $GLOBALS["q"] = $n; return $n; } for ($i = 0; $i < 3; $i++) { static $s = 1; $s += keep_count(); } echo $s, $q, "\n";');
