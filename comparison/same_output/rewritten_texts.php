<?php
// Strings and lists written over the ones a variable held, and short ones
// put together at once (epic 20, story 4): none may change a value that is
// still used, and all are as when each is made anew.

// explode, over a list that is used elsewhere, longer, moved, a table or
// no list.
function show_list($l, $a) { echo $l, ' ', count($a), ' ', implode('|', $a), ' ', key($a), ' ', current($a), "\n"; }
function split_lines() {
    $p = []; $kept = [];
    foreach (['a,b,c', 'aa,bb,cc', 'aaaa,bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb,c', ',,', 'x,y', 'xx,yy', 'q', '', 'aa,b,cc', str_repeat('z', 300) . ',1,22', '1,22,' . str_repeat('w', 5000), 'a,b,c'] as $line) {
        $p = explode(',', $line); show_list('plain', $p);
        $p[] = 'more'; $p = explode(',', $line); show_list('grown', $p);
        next($p); $p = explode(',', $line); show_list('moved', $p);
        $q = $p; $p = explode(',', $line . 'e'); show_list('copy', $q); show_list('new', $p);
        $first = $p[0]; $p = explode(',', $line . 'long tail'); echo $first, "\n"; show_list('first', $p);
        $kept[] = $p; $p = explode(',', strrev($line)); show_list('kept', $p);
        $p = explode(',', $p[count($p) - 1] . ',' . $p[0]); show_list('own', $p);
        $p = explode(substr($p[0], 0, 1) ?: ',', $p[0]); show_list('own2', $p);
        $p = [1, [2], 3.5]; $p = explode(',', $line); show_list('mixed', $p);
        $p = [[1, 2], [3, 4], [$line]]; $p = explode(',', $line, 3); show_list('nested', $p);
        $p = explode(',', $line, -1); show_list('less', $p); $p = explode(',', $line, 2); show_list('two', $p);
        $p[] = 'after'; var_dump($p);
        $r = &$p[0]; $p = explode(',', $line); show_list('ref', $p); echo $r, "\n"; unset($r);
        $h = &$p; $h = explode(',', $line . '!'); show_list('shared', $p); unset($h);
        $p = ['k' => 1, 'l' => 'x', 'm' => 'y']; $p = explode(',', $line); show_list('table', $p);
    }
    foreach ($kept as $k) { show_list('list', $k); }
    $p = ['aa,bb,cc', 'yy', 'zz']; $p = explode(',', $p[0]); show_list('self', $p);
    $p = ['aa,bb,cc', ',', 'zz']; $p = explode($p[1], $p[0]); show_list('self', $p);
    foreach ($p as $i => $v) { $p = explode(',', "$v,$i$i,$v$v"); show_list('walk', $p); }
    for ($i = 0; $i < 4000; $i++) { $n = rand(0, 100000); $m = str_repeat('m', $i % 40); $t = explode(' ', "$n $m $i"); if ((int) $t[0] !== $n || $t[1] !== $m || $t[2] !== (string) $i) { echo "bad $i\n"; } if ($i % 7 == 0) { $held = $t; } elseif ($i % 7 == 3 && $held[2] !== (string) ($i - 3)) { echo "lost $i\n"; } }
    echo memory_get_usage() > 0 ? "end\n" : '';
}
split_lines(); split_lines();
for ($i = 0; $i < 5; $i++) { $g = explode('-', "a$i-bb$i-ccc$i"); show_list('global', $g); $g[1] .= 'x'; }

// A string compared with parts that are joined, of every type and length,
// with PHP's warnings about parts after one that differs.
function compare_joins($long) {
    $same = 0; $t = 0;
    foreach (['', 'a', 'abc', str_repeat('q', 15), str_repeat('q', 16), str_repeat('q', 17), str_repeat('w', 40), $long] as $s) {
        foreach ([0, 7, 9999, 10000, 99999999, 100000000, -1, -12345678, PHP_INT_MAX, PHP_INT_MIN, 1.5, -0.0, true, false, null, 'zz', ''] as $n) {
            $whole = 'x' . $s . '-' . $n . ':' . $s . $n;
            foreach ([$whole, $whole . 'y', substr($whole, 0, -1), 'y' . $whole, strrev($whole), '', 'x', 'x' . $s, 'x' . $s . '-'] as $o) {
                $t++;
                $r = ($o === "x$s-$n:$s$n") . '|' . ($o !== "x$s-$n:$s$n") . '|' . ("x$s-$n:$s$n" === $o) . '|' . ($o == "x$s-$n:$s$n") . '|' . ($o != "x$s-$n:$s$n");
                $e = strcmp($o, $whole) === 0 ? '1||1|1|' : '|1|||1';
                if ($r !== $e) { echo "bad ", strlen($s), ' ', var_export($n, true), ' ', $o, ' ', $r, "\n"; }
                $same += $o === "x$s-$n:$s$n" ? 1 : 0;
            }
        }
    }
    echo "$same $t\n";
}
compare_joins(str_repeat('long', 100)); compare_joins(str_repeat('L', 254));
function compare_warned($o, $k) { if ($k) { $u = 'set'; } var_dump($o === "a$o-$u-b"); var_dump("a-$u-$o" !== $o); $a = [1]; var_dump($o === "zz-$a-$o"); $f = NAN; var_dump($o === "b$f-$o"); }
compare_warned('q', true); compare_warned('q', false); compare_warned('aq-', false);
$bad = 0; for ($i = 0; $i < 5000; $i++) { $n = rand(0, 200000); $m = rand(0, 200000); $l = str_repeat('k', $i % 37); $o = "$l$n/$m;$l"; if ($o !== "$l$n/$m;$l" || $o === "$l$m/$n;$l" && $n !== $m) { $bad++; } } echo $bad, "\n";

// The case of letters, for strings of every short length, next to others.
function join_held($l) { $r = ""; foreach ($l as $v) { $r .= is_array($v) ? "[" . implode("|", $v) . "]" : $v . ";"; } return $r; }
$all = ''; for ($i = 0; $i < 256; $i++) { $all .= chr($i); }
for ($l = 0; $l < 36; $l++) { for ($o = 0; $o < 256; $o += 51) { $s = substr($all . $all, $o, $l); $u = strtoupper($s); $d = strtolower($s);
  $near = [str_repeat('n', $l), $u . '', str_repeat('m', $l)]; $k = strtoupper($s); $n2 = str_repeat('N', $l);
  echo $u, $d, strlen($u), " ", $near[0] . $near[1] . $near[2] . $k . $n2, "\n"; } }
$held = []; for ($i = 0; $i < 300; $i++) { $held[] = strtoupper(substr('abcdefghijklmnopqrstuvwxyz', 0, $i % 27)); $held[] = trim(' ' . substr('ABCDEFGHIJKLMNOPQRSTUVWXYZ', 0, $i % 27) . ' '); $held[] = explode(',', substr('ab,cdefg,hijklmnop,qrstuvwxyzabcdefghi,z', 0, $i % 42)); $held[] = str_replace('b', 'BB', substr('abcdefghijklmnopqrstuvwxyz', 0, $i % 27)); }
echo join_held($held), "\n";

// Whole numbers of every length in a string.
$check = 0;
foreach ([0, 9, 10, 99, 100, 999, 1000, 9999, 10000, 99999, 100000, 1234567, 9999999, 10000000, 99999999, 100000000, 100000001, 123456789012, PHP_INT_MAX] as $n) {
    foreach ([$n, -$n] as $m) { $s = "a$m,$n;"; echo $m, ' ', $s, ' ', 'x' . $m, ' ', (string) $m, ' ', "$m", ' ', "$m" === (string) $m ? 'y' : 'n', ' ', strlen("$m"), ' ', "k$m.$m" === "k" . $m . '.' . $m ? 'y' : 'n', "\n"; }
}
echo PHP_INT_MIN, " $m ", PHP_INT_MIN . '', "\n";
for ($i = 0; $i < 20000; $i++) { $r = rand(-200000000, 200000000); $t = "<$r|$i>"; if ((int) substr($t, 1) !== $r || $t !== '<' . $r . '|' . $i . '>') { echo "bad $r $i $t\n"; } $check += strlen($t) - strlen((string) $r) - strlen("$i"); }
echo $check, "\n";
