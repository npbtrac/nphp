<?php
// Types of parameters and of returned values, with lists of values:
// `...$rest`, `...$list`, `func_get_args`, and an array taken apart.
function sum_all(int $first, ?string $label = null, ...$rest): int { $t = $first; foreach ($rest as $v) { $t += $v; } echo $label, count($rest), "\n"; return $t; }
echo sum_all("5"), "|", sum_all(1, 'x', 2, 3), "|", sum_all(...[1, 'y', 4, 5, 6]), "\n";
function k($x) { $s = ''; foreach ((array) $x as $key => $v) { $s .= $key . '=>' . ($v === (int) "$v" ? 'i' : ($v === "$v" ? 's' : 'o')) . $v . ','; } return $s . "\n"; }
function all_of(int $a, float $b = 2) { return func_get_args(); }
echo k(all_of("7")), k(all_of("7", 3, "z")), k(call_user_func_array('all_of', ["8", "9"]));
$f = 'call_user_func_array'; echo k($f('all_of', ["8", 9]));
$g = 'call_user_func'; echo k($g('all_of', "8", 9));
function pick(int $a, ...$r): string { return $r[1] . $a . count($r); }
for ($i = 0; $i < 3; $i++) echo pick("$i", 'p', $i * 2), ' ';
function pick_i(int $a, ...$r): int { return $r[0]; }
for ($i = 0; $i < 3; $i++) echo k(pick_i("$i", "$i", $i * 2));
function pair(int $n): array { return [$n - 1, $n + 1]; }
for ($i = 0; $i < 3; $i++) { [$lo, $hi] = pair("$i"); echo $lo, $hi, k($lo), ' '; }
['a' => $q] = ['a' => pair(4)]; echo implode_it($q), "\n";
function implode_it(array $list): string { $s = ''; foreach ($list as $v) $s .= $v . ','; return $s; }
function mixed_rest(int $a, mixed ...$r): ?int { return $r[0] ?? null; }
echo k(mixed_rest(1)), k(mixed_rest(1, "5"));
$pair = ["3", 4]; function add2(int $a, float $b): float { return $a + $b; }
echo k(add2(...$pair)); $l = "5"; $pair = [$l, 2]; echo k(add2(...$pair)), $pair[0] + 1, k($pair);
function low_high(int $x): array { return ['low' => $x - 1, 'high' => "h$x"]; }
['low' => $low, 'high' => $high] = low_high("9"); echo k($low), k($high);
function takes_s(string $s, ...$z) { return [$s, ...$z]; }
echo k(takes_s(5, 6, 7));
function swap_s(string $a, string $b): array { return [$b, $a]; }
for ($i = 0; $i < 2; $i++) { $x = $i; $y = $i + 5; [$x, $y] = swap_s($x, $y); echo k($x), k($y); }
eval('function ev(int $a, ...$r): string { return $a . count($r); } echo ev(...["4", 5, 6]), k([$f("ev", ["6"]), $g("all_of", "4")[0]]);');
echo $f('ev', ["7", 1]), ev(...["8"]), "\n";
