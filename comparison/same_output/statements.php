<?php
// The statements of epic 17, story 7, in both modes as in PHP: do, switch,
// match, break, continue, every form of for, if and while, and print.
$i=0; do { echo $i; $i++; } while ($i<3); do echo "x"; while(false); echo "\n"; unset($i);
do { echo 1; continue; } while ($u); echo 2; echo "\n"; unset($u);
for($i=0;$i<3;$i++) { do { if ($i==1) continue 2; echo $i; break; } while (true); echo "e"; } echo "\n"; unset($i);
$a=5; switch($a){case 1: echo 1; case 5: echo 5; case 6: echo 6; break; default: echo "d";} echo "\n"; unset($a);
switch($a){case 1: echo 1;
 case 2: echo 2; default: echo 3;} echo "\n"; unset($a);
switch($a){default: echo "d"; case 3: echo 3;} echo "\n"; unset($a);
switch("1"){case 1: echo "one"; break; case "1": echo "s";} echo "\n";
switch(3){case 1; echo 1; case 3; echo 3; default; echo $u;} echo "\n"; unset($u);
$x=3; switch($x){case 1; echo 1;
 case
 3; echo 3; default; echo (int)"5";} echo "\n"; unset($x);
for($i=0;$i<5;$i++){ switch($i){case 1: continue; case 2: continue 2; case 3: break 2;} echo $i; } echo "\n"; unset($i);
switch(1){case 1: continue; } echo "\n";
switch(1){
} echo "\n";
switch($u){} echo "\n"; unset($u);
switch($u){default: echo "d";} echo "\n"; unset($u);
switch(true){case NAN: echo "n";} echo "\n";
switch (false) { case 0: echo "z"; case $u: echo "q"; } echo "\n"; unset($u);
switch (true) { case $a ?? false: echo 1; break; case 3 > 2: echo "gt"; break; default: echo "no"; } echo "\n"; unset($a);
switch (NULL) { case "": echo "e"; break; case false: echo "f"; } echo "\n";
$i=0; while (true) { while (true) { $i++; if ($i>3) break 2; continue 2; } } echo $i; echo "\n"; unset($i);
for ($i=0, $j=10; $i<$j; $i++, $j--); echo $i, $j; echo "\n"; unset($i, $j);
for ($i=0; $u, $i<3; $i++) echo $i; echo "\n"; unset($i, $u);
for ($i=0; $i++, $i<3;) echo $i; echo "\n"; unset($i);
for ($i=0;;) { if ($i++ > 3) break; } echo $i; echo "\n"; unset($i);
for ($i=0; $i<3; $i++): echo $i; endfor; echo "x"; echo "\n"; unset($i);
$i=0; while ($i<3): echo $i; $i++; endwhile; echo "\n"; unset($i);
if (0): echo 1; elseif (1): echo 2; else: echo 3; endif; echo "\n";
if (0) { echo 1; } else if (1): echo 3; endif; echo 4; echo "\n";
if (0) echo 1; else if (1) echo 2; else echo 3; echo "\n";
if (1) if (0) echo 1; else echo 2; echo "\n";
if (0) echo 1; elseif (0) echo 2; else { echo 3; } echo "\n";
switch (2): case 1: echo 1; case 2: echo 2; endswitch; echo "z"; echo "\n";
switch (1) { ; case 1: echo "semi"; } echo "\n";
while(1) { break (1); } echo "ok"; echo "\n";
while(1) { break 0x1; } echo "ok"; echo "\n";
echo match(5) {1,2 => "a", 5 => "b", default => "c"}; echo "\n";
echo match(7) {1,2, => "a", 5 => "b", default, => "c",}; echo "\n";
echo match(true) {$a ?? false => "a", 3>2 => "b"}; echo "\n"; unset($a);
echo match($u) {default => "d"}; echo "\n"; unset($u);
echo match($u) {1 => 2, "b" => 3, default => "t"}; echo "\n"; unset($u);
echo match(
$u
) {
1 => 2,
 null => 3
}; echo "\n"; unset($u);
echo match($u) {true => 1, false => 2, null => 3}; echo "\n"; unset($u);
echo match(2) {1+1 => "two"}; echo "\n";
echo match(2) {$x=2 => $x}; echo "\n"; unset($x);
$a=1; echo match($a++) {$a-1 => "was", 2 => "n"}, $a; echo "\n"; unset($a);
match(1) {1 => print("hi")}; echo "\n";
$r = match(1) {1 => match(2) {2 => "in"}}; echo $r; echo "\n"; unset($r);
$f='DIE'; $f("d"); echo "\n"; unset($f);
echo print 1; echo "\n";
print 1 and 0; echo "\n";
echo 1 + print 2 + 3; echo "\n";
print("a") . "b"; echo "\n";
$x = print "q"; echo $x; echo "\n"; unset($x);
print $u; echo "\n"; unset($u);
print
$u
; echo "\n"; unset($u);
print print print 3; echo "\n";
1 && print "y"; echo "\n";
echo -print 5; echo "\n";
const
A
=
1, B = 2,
A = 4; echo "\n";
$f = "a"; switch (__FUNCTION__) { case "": echo "top"; } echo "\n"; unset($f);
{ echo 1; { echo 2; } } echo "\n";
echo match(1) {1 => 2} + 1; echo "\n";
while ($i ?? 0 < 3) { break; } echo "k"; echo "\n"; unset($i);
echo match(true) {1 <=> 2 => "a", default => "b"}; echo "\n";
echo match(1) {1 <=> 0 => "a", default => "b"}; echo "\n";
switch(true) {case 2 <=> 1: echo "x";} echo "\n";
echo match(false) {!1 => "a"}; echo "\n";
echo match(true) {$a = 5 => $a, default => "no"}; echo "\n"; unset($a);
echo match(true) {(bool)"x" => "a"}; echo "\n";
switch ("abc") { case 0: echo "zero"; break; case "abc": echo "abc"; } echo "\n";
switch ("1e1") { case "10": echo "num"; } echo "\n";
switch (1.5) { case "1.5": echo "f"; } echo "\n";
$a = "long string that is more than twenty-two bytes"; switch ($a) { case "long string that is more than twenty-two bytes": echo "same"; } echo match($a) { "x" => 1, $a => $a . "!" }; echo "\n"; unset($a);
$a = 1; switch ($a) { case 1: $a = 2; case 2: unset($a); case 3: echo $a; } echo $a ?? "gone"; echo "\n"; unset($a);
$a = 1; switch ($a++) { case 1: echo $a; } echo "\n"; unset($a);
$a = 3; switch ($a) { case $a = 5: echo "n"; break; case 5: echo "five"; } echo "\n"; unset($a);
$s = "x"; for ($i = 0; $i < 3; $i++) { $s .= match($i) { 0 => "a", 1 => "b", 2 => $s }; } echo $s; echo "\n"; unset($i, $s);
$i = 10; while ($i--) { if ($i % 2) continue; if ($i < 4) break; echo $i; } echo "\n"; unset($i);
$i = 10; do { if ($i % 2) continue; echo $i; } while ($i-- > 3); echo "\n"; unset($i);
for ($i = 0; $i < 5; $i++) { if ($i == 2) { unset($z); continue; } $z = 1; } echo $z; echo "\n"; unset($i, $z);
for ($i = 0; $i < 3; $i++) { if ($i == 1) break; $q = 5; } echo $q; echo "\n"; unset($i, $q);
do { if (1) break; $q = 5; } while (0); echo $q; echo "\n"; unset($q);
do { if (1) continue; $q = 5; } while ($q); echo "e"; echo "\n"; unset($q);
$q=1; do { if (1) { unset($q); continue; } } while ($q); echo "e"; echo "\n"; unset($q);
$q=1; switch (1) { case 1: unset($q); break; } echo $q; echo "\n"; unset($q);
$q=1; switch (2) { case 1: unset($q); } echo $q; echo "\n"; unset($q);
switch (1) { case 1: $q = 1; break; default: } echo $q; echo "\n"; unset($q);
while (true) { if (isset($d)) break; $d = 1; } echo $d; echo "\n"; unset($d);
$n = 0; for (;;) { for (;;) { if (++$n > 5) break 2; if ($n % 2) continue 2; echo $n; } } echo "\n"; unset($n);
switch (1): case 1: if (1): echo 1; endif; while (0): endwhile; endswitch; echo "\n";
for ($i = 0; $i < 2; $i++): switch ($i): case 0: continue 2; case 1: echo "one"; endswitch; endfor; echo "\n"; unset($i);
echo match(1) {1 => 2,}; echo "\n";
while (1) break; echo "ok"; echo "\n";
while (1) { break
; } echo "ok"; echo "\n";
echo match(
$u
) {
1 => 2,
 1+1 => 2, 
2.5=>4, 
 null => 3
}; echo "\n"; unset($u);
switch(
$u
) {
case 1:
case 1+1: 
case 2.5: 
 case 1+2:
 case 6:}; echo "\n"; unset($u);
switch(
$u
) {
case 1:
case "a": 
 case 1+2:
 case 6:}; echo "\n"; unset($u);
switch(
$u
) {
case 1:
case 2: 
 case true: case
 false: 
 case 6:}; echo "\n"; unset($u);
switch(
$u
) {
case $a ?? 1:
case true: case
 false: 
 case 6:}; echo "\n"; unset($a, $u);
switch(
$u
) {
case 1:
case 1+1: 
case PHP_INT_MAX: 
 case 1+2:
 case 6:}; echo "\n"; unset($u);
echo match($b) {
 (0 . '12ab') => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 'z' => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 5 => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 ('a' . 'b') => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 ('a' . 5) => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (2.5 . 2) => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 1+1 => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (string)1 => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (int)"5" => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (int)"5x" => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 1, (2.5 . 2.5) => 1,
 true => 4,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (5.0 . "a") => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (true . "a") => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (null . "a") => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 -5 => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 ~5 => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (5 === 5) => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (5 && 6) => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (null ?? 6) => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 "abc"[1] => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 PHP_INT_MAX => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 (5 <=> 4) => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 6/3 => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 6/4 => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 2**3 => 1,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 5 => 1,
 6 => 3,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 5,
 6 => 3,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 5,
 "a" => 3,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 "b",
 "a" => 3,
 default => 2}; echo "\n"; unset($b);
echo match($b) {
 1+1,
 "a" . "b" => 3,
 default => 2}; echo "\n"; unset($b);
echo match($b) { ((isset($b) || 1) ? 1 : 0) => 5, default => $c }; echo "\n"; unset($b, $c);
echo match($b) { (1 ? 1 : 0) => 5, default => $c }; echo "\n"; unset($b, $c);
echo match($c) { (1e19 . null), match(true) { default => 4 } => 1, default => 3 }; echo "\n"; unset($c);
echo match($b) { default => 1, (eval('unset($b); return 9;')) => 3, ((isset($a) || $b) ? 1 : 0) => 4, ($b = 0) => 7 }; echo "\n"; unset($a, $b);
echo match($b) { ((isset($c) || true) ? 1 : 0), match(2.5) { default => 1, (float) 1e19 => 1 } => 5, default => 9}; echo "\n"; unset($b, $c);
$x = match(true) { match($b) { ((isset($c) || true) ? 1 : 0) => 4, default => 6 } => $c, default => 5 }; echo "\n"; unset($b, $c, $x);
$p = 0; $i = 4; eval('$p += match ($i % 3) { 0 => 1, 1, 2 => 2 };'); echo $p; echo "\n"; unset($i, $p);
$p = 0; $i = 4; eval('echo match ($i % 3) { 0 => 1, 1, 2 => 2 };'); echo "\n"; unset($i, $p);
$p = 0; $i = 4; eval('switch ($i) { default: echo match ($i % 3) { 0 => 1, 1, 2 => 2 };}'); echo "\n"; unset($i, $p);
for ($i = 0; $i < 4; $i++) { eval('echo match ($i % 3) { 0 => 1, 1, 2 => 2 };'); } echo "\n"; unset($i);
for ($i = 0; $i < 9; $i++) { eval('switch ($i % 5) { case 0: echo "z"; case 1: echo "o"; break; default: echo match ($i % 3) { 0 => 1, 1, 2 => 2 };}'); } echo "\n"; unset($i);
$p = 0; for ($i = 0; $i < 9; $i++) { eval('switch ($i % 5) { case 0: echo "z"; case 1: echo "o"; break; default: $p += match ($i % 3) { 0 => 1, 1, 2 => 2 };}'); } echo $p; echo "\n"; unset($i, $p);
$p = 0; for ($i = 0; $i < 9; $i++) { eval('for ($j = 0; $j < 3; $j++) { $k = $j * 3; unset($k); $p += match ($i % 3) { 0 => 1, 1, 2 => 2 };}'); } echo $p; echo "\n"; unset($i, $j, $k, $p);
$i = 4; echo match ($i % 3) { 0 => 1, 1, 2 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i % 3) { 0 => 1, 1, 2 => 2 }; echo "\n"; unset($i);
$i = 5; switch ($i % 3) { case 0: echo 0; case 1: echo 1; case 2: echo 2; } echo "\n"; unset($i);
$i = 5; switch ($i . "a") { case 0: echo 0; case "x": echo 1; case "5a": echo 2; } echo "\n"; unset($i);
$i = 5; switch ($i + 1) { case 0: echo 0; case $i: echo 1; case 6: echo 2; } echo "\n"; unset($i);
$i = 5; switch ($i / 2) { case 0: echo 0; case 2.5: echo 1; } echo "\n"; unset($i);
$s = "xyz"; $k = 1; switch ($s[0]) { case "a": echo 0; case "y": echo 1; case "x": echo 2; } echo "\n"; unset($k, $s);
$s = "xyz"; $k = 1; switch ($s[$k]) { case "a": echo 0; case "x": echo 1; case "y": echo 2; } echo "\n"; unset($k, $s);
$s = "xyz"; $k = 1; echo match ($s[$k]) { "a" => 0, "x" => 1, "y" => 2 }; echo "\n"; unset($k, $s);
$s = "xyz"; $k = 1; echo match ($s[0]) { "a" => 0, "y" => 1, "x" => 2 }; echo "\n"; unset($k, $s);
$i = 5; echo match ($i * 2) { 1 => 1, 10 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i + 2) { 1 => 1, 7 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i - 2) { 1 => 1, 3 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i & 4) { 1 => 1, 4 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i <=> 4) { 0 => 1, 1 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i . 4) { "0" => 1, "54" => 2 }; echo "\n"; unset($i);
$i = 5; echo match ("n$i") { "0" => 1, "n5" => 2 }; echo "\n"; unset($i);
$i = 5; echo match ((string) $i) { "0" => 1, "5" => 2 }; echo "\n"; unset($i);
$i = 5; echo match ((int) "$i") { 0 => 1, 5 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i++) { 0 => 1, 5 => 2 }; echo "\n"; unset($i);
$i = 5; echo match (++$i) { 0 => 1, 6 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($j = $i) { 0 => 1, 5 => 2 }; echo "\n"; unset($i, $j);
$i = 5; echo match ($i ?? 3) { 0 => 1, 5 => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i ?: 3) { 0 => 1, 5 => 2 }; echo "\n"; unset($i);
$i = 5; switch ($i % 3) { case 0.5: case true: echo "t"; } switch ($i > 3) { case false: echo 1; case true: echo 2; } echo "\n"; unset($i);
$i = 5; echo match ($i > 3) { false => 1, true => 2 }; echo "\n"; unset($i);
$i = 5; echo match (isset($i)) { false => 1, true => 2 }; echo "\n"; unset($i);
$i = 5; echo match (!$i) { true => 1, false => 2 }; echo "\n"; unset($i);
$i = 5; echo match ($i / 2) { 5 => 1, 2.5 => 2 }; echo "\n"; unset($i);
$i = 5; echo match (PHP_INT_MAX % $i) { 5 => 1, 2 => 2 }; echo "\n"; unset($i);
