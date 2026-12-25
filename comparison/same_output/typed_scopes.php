<?php
// Types with what reaches the variables of a scope by their names: `$GLOBALS`,
// `extract`, `compact`, `get_defined_vars` and `$$name`.
function set_total(int $value): void { $GLOBALS['total'] = "text$value"; }
function name_type($v): string { return $v === null ? 'null' : ($v === (int) $v ? 'int' : ($v === (float) $v ? 'float' : ($v === (string) $v ? 'string' : 'other'))); }
function take_number(int|string $value): string { return name_type($value) . ':' . $value; }
function only_int(int $value): string { return name_type($value) . ":$value"; }
function show_list(array $l): string { $t = ''; foreach ($l as $k => $v) { $t .= "$k=" . name_type($v) . "$v,"; } return $t; }
$total = rand(5, 5);
echo take_number($total), "\n";
set_total(3);
echo take_number($total), "\n";
$total = 7;
$GLOBALS['total'] = '12';
echo only_int($total), "\n";
$total = 1.0; unset($GLOBALS['total']);
echo take_number($total ?? 'none'), "\n";
$total = 5; extract(['total' => '44']); echo only_int($total), take_number($total), "\n";
$total = 5; $name = 'total'; $$name = '45'; echo only_int($total), take_number($total), "\n";
function typed_list(array $list): array { $a = 1; $b = 2; extract($list); $c = only_int($a); return compact('a', 'b', 'c'); }
echo show_list(typed_list(['a' => '3', 'b' => 'q'])), "\n";
function vars(int $a, ?string $b = null, float $c = 3): array { $d = $a * 2; return get_defined_vars(); }
echo show_list(vars('4', c: 5)), "\n";
function copied(float $x): float { return $GLOBALS['factor'] * $x; }
$factor = rand(3, 3); $sum = 0; for ($i = 0; $i < 5; $i++) { $sum += copied($i); } echo show_list([$sum]), "\n";
function given(): int { extract(['r' => '9']); return $r; }
function given_two(): string { $r = 1; $GLOBALS['r'] = 'x'; return $r; }
echo show_list([given(), given_two()]), "\n";
$total = 6; $text = 'total'; echo show_list(compact('text', 'total')), only_int($GLOBALS[$text]), "\n";
