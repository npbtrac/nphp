<?php
// Strings: quotes and escapes, joining every type, numeric strings as numbers.
echo 'single \' quote \\ backslash \n stays', "\n";
echo "double \t tab \\ \" \$ dollar \q stays", "\n";
echo 'a' . 'b', 'a' . 1, 1 . 'a', 1.5 . 'x', true . '|' . false . '|' . null, "\n";
echo 'a' . 1 + 2, ' ', 1 + 2 . 'a', "\n";
$s = ''; $n = 0; while ($n < 10) { $s = $s . $n; $n++; } echo $s, "\n";
$t = 'x'; $u = $t; $t = $t . 'y'; echo $t, $u, "\n";
echo '5' + 3, ' ', '1.5' + 1, ' ', ' 7' * 2, ' ', '1e3' / 10, ' ', '10' % '4', ' ', -'3', "\n";
$p = '5'; $p++; echo $p, ' '; $q = '2.5'; $q--; echo $q, ' '; $z = null; $z++; echo $z, "\n";
$m = 'two
lines'; echo $m, "\n";
echo "", '', "\n";
echo 'é', "ü", '日本', "\n";
