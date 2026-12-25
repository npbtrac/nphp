<?php
// Two names with one value, and what ends it.
$first = 1; $second = &$first; $second = 2; echo $first, "\n";
$first .= 'x'; echo $second, "\n";
unset($second); $second = 'own'; echo $first, ' ', $second, "\n";
$third = &$missing; var_name_check($missing); $third = 5; echo $missing, "\n";
function var_name_check($value) { echo $value === null ? "null\n" : "set\n"; }
$left = 'l'; $right = 'r'; $name = &$left; $name = &$right; $name = 'n'; echo $left, $right, "\n";
$self = 3; $self = &$self; $self++; echo $self, "\n";
$a = $b = 1; $c = &$a; $d = &$c; unset($a); $d++; echo $c, $d, $b, "\n";
echo ($e = &$b) + 1, "\n";
// Arrays: elements that are shared, copies, and new places.
$value = 1; $list = [&$value, 10]; $copy = $list; $copy[0] = 2; $copy[1] = 20;
echo $value, ' ', $list[0], ' ', $list[1], ' ', $copy[1], "\n";
unset($value); $later = $list; $later[0] = 7; echo $list[0], "\n";
unset($copy, $later); $alone = $list; $alone[0] = 9; echo $list[0], "\n";
$table = []; $place = &$table['a']['b']; $place = 'deep'; echo $table['a']['b'], count($table), "\n";
$source = 'x'; $table[] = &$source; $source = 'y'; echo $table[0], "\n";
$row = &$table['a']; $row['c'] = 3; echo count($table['a']), "\n"; unset($row);
$pair = ['k' => &$source, 'n' => 1]; $pair['k'] .= 'z'; echo $source, "\n";
$pair_list = [1, 2]; [$one, &$two] = $pair_list; $two = 9; echo $one, $pair_list[1], "\n";
