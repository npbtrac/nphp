<?php
// Every kind of value in a variable used with `&`, in every step.
$v = 7; $w = &$v;
echo $v == $w ? "eq" : "ne", $v === $w ? "id" : "ni", isset($v) ? 1 : 0, empty($v) ? 1 : 0, (bool) $v ? 1 : 0, !$v ? 1 : 0, "\n";
foreach ((array) $v as $x) { echo $x, "|"; }
if ($v) { echo "yes"; } while ($w) { echo "w"; break; }
echo $v ?: "none", $v ?? "null", "\n";
switch ($v) { case 7: echo "seven"; break; case "ab": echo "ab"; break; default: echo "other"; }
echo match (true) { $v === null => "N", $v > 2 => "big", default => "small" }, "\n";
echo "$v-{$w}", $v . $w, (int) $v, (string) $v, "\n";
echo $v[0] ?? "no", "\n";
echo $v + 1, 2 * $v, $v - $w, -$v, $v ** 2, $v <=> 3, $v % 4, $v | 1, $v << 1, "\n";
$w++; $v--; ++$v; $v += 3; $v *= 2; echo $w, "\n"; for ($v = 0; $v < 3; $v++) { echo $w; } echo "\n"; for ($q = 0, $lim = &$top, $top = 4; $q < $lim; $q += 1) { echo $q; } echo "\n";
unset($v, $w);
$v = 2.5; $w = &$v;
echo $v == $w ? "eq" : "ne", $v === $w ? "id" : "ni", isset($v) ? 1 : 0, empty($v) ? 1 : 0, (bool) $v ? 1 : 0, !$v ? 1 : 0, "\n";
foreach ((array) $v as $x) { echo $x, "|"; }
if ($v) { echo "yes"; } while ($w) { echo "w"; break; }
echo $v ?: "none", $v ?? "null", "\n";
switch ($v) { case 7: echo "seven"; break; case "ab": echo "ab"; break; default: echo "other"; }
echo match (true) { $v === null => "N", $v > 2 => "big", default => "small" }, "\n";
echo "$v-{$w}", $v . $w, (int) $v, (string) $v, "\n";
echo $v[0] ?? "no", "\n";
echo $v + 1, 2 * $v, $v - $w, -$v, $v ** 2, $v <=> 3, "\n";
$w++; $v--; ++$v; $v += 3; $v *= 2; echo $w, "\n"; for ($v = 0; $v < 3; $v++) { echo $w; } echo "\n"; for ($q = 0, $lim = &$top, $top = 4; $q < $lim; $q += 1) { echo $q; } echo "\n";
unset($v, $w);
$v = 'ab'; $w = &$v;
echo $v == $w ? "eq" : "ne", $v === $w ? "id" : "ni", isset($v) ? 1 : 0, empty($v) ? 1 : 0, (bool) $v ? 1 : 0, !$v ? 1 : 0, "\n";
foreach ((array) $v as $x) { echo $x, "|"; }
if ($v) { echo "yes"; } while ($w) { echo "w"; break; }
echo $v ?: "none", $v ?? "null", "\n";
switch ($v) { case 7: echo "seven"; break; case "ab": echo "ab"; break; default: echo "other"; }
echo match (true) { $v === null => "N", $v > 2 => "big", default => "small" }, "\n";
echo "$v-{$w}", $v . $w, (int) $v, (string) $v, "\n";
echo $v[0] ?? "no", "\n";
$v .= "c"; $v++; echo $w, $v[1], $v[-1], "\n";
unset($v, $w);
$v = null; $w = &$v;
echo $v == $w ? "eq" : "ne", $v === $w ? "id" : "ni", isset($v) ? 1 : 0, empty($v) ? 1 : 0, (bool) $v ? 1 : 0, !$v ? 1 : 0, "\n";
foreach ((array) $v as $x) { echo $x, "|"; }
if ($v) { echo "yes"; } while ($w) { echo "w"; break; }
echo $v ?: "none", $v ?? "null", "\n";
switch ($v) { case 7: echo "seven"; break; case "ab": echo "ab"; break; default: echo "other"; }
echo match (true) { $v === null => "N", $v > 2 => "big", default => "small" }, "\n";
echo "$v-{$w}", $v . $w, (int) $v, (string) $v, "\n";
echo $v[0] ?? "no", "\n";
echo $v + 1, 2 * $v, $v - $w, -$v, $v ** 2, $v <=> 3, $v % 4, $v | 1, $v << 1, "\n";
unset($v, $w);
$v = true; $w = &$v;
echo $v == $w ? "eq" : "ne", $v === $w ? "id" : "ni", isset($v) ? 1 : 0, empty($v) ? 1 : 0, (bool) $v ? 1 : 0, !$v ? 1 : 0, "\n";
foreach ((array) $v as $x) { echo $x, "|"; }
if ($v) { echo "yes"; } while ($w) { echo "w"; break; }
echo $v ?: "none", $v ?? "null", "\n";
switch ($v) { case 7: echo "seven"; break; case "ab": echo "ab"; break; default: echo "other"; }
echo match (true) { $v === null => "N", $v > 2 => "big", default => "small" }, "\n";
echo "$v-{$w}", $v . $w, (int) $v, (string) $v, "\n";
echo $v[0] ?? "no", "\n";
echo $v + 1, 2 * $v, $v - $w, -$v, $v ** 2, $v <=> 3, $v % 4, $v | 1, $v << 1, "\n";
unset($v, $w);
$v = [3, 1]; $w = &$v;
echo $v == $w ? "eq" : "ne", $v === $w ? "id" : "ni", isset($v) ? 1 : 0, empty($v) ? 1 : 0, (bool) $v ? 1 : 0, !$v ? 1 : 0, "\n";
foreach ((array) $v as $x) { echo $x, "|"; }
if ($v) { echo "yes"; } while ($w) { echo "w"; break; }
echo count($v ?? []), "\n";
switch ($v) { case 7: echo "seven"; break; case "ab": echo "ab"; break; default: echo "other"; }
echo match (true) { $v === null => "N", $v > 2 => "big", default => "small" }, "\n";
$v[] = 5; $w["k"]["j"] = 6; $v[0]++; $w[1] .= "x"; unset($v[2]); foreach ($w as $x => $y) { echo $x; } echo count($v), $v[0], $w[1], $v["k"]["j"], isset($w["k"]["z"]) ? 1 : 0, "\n"; $w += [9 => 1]; echo count([...$v, ...$w]), "\n"; [$one, $two] = $v; echo $one, $two, "\n"; foreach ($v as $w) { echo "."; } echo "\n"; unset($w); $v = 1; 
unset($v, $w);
