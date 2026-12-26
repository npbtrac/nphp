<?php
// Two variables with one value (`$second = &$first`), and what ends it.
$first = 1; $second = &$first; $second = 2; echo $first, "\n";
$first .= 'x'; echo $second, "\n";
unset($second); $second = 'own'; echo $first, ' ', $second, "\n";
$third = &$missing; echo $missing === null ? "null\n" : "set\n"; $third = 5; echo $missing, "\n";
$left = 'l'; $right = 'r'; $name = &$left; $name = &$right; $name = 'n'; echo $left, $right, "\n";
$self = 3; $self = &$self; $self++; echo $self, "\n";
$a = $b = 1; $c = &$a; $d = &$c; unset($a); $d++; echo $c, $d, $b, "\n";
echo ($e = &$b) + 1, "\n";
unset($e); echo $e; echo isset($e) ? 1 : 0, $e ?? 'none', "\n";
$list = [1]; $same = &$list; $copy = $list; $same[] = 2; $list[5]['k'] = 'v'; echo count($list), count($copy), $same[5]['k'], "\n";
foreach ($list as $key => $value) { if ($key < 2) { echo $key, $value, ' '; } } echo "\n";
unset($same[0]); echo count($list), empty($same) ? 'e' : 'f', "\n";
function count_up($limit) { $total = 0; $sum = &$total; for ($i = 0; $i < $limit; $i++) { $sum += $i; } return $total; }
echo count_up(10), count_up(3), "\n";
function hold_text($text) { $other = &$text; $other .= '!'; $third = $other; $third .= '?'; return $text . $third; }
echo hold_text('hey'), "\n";
$i = 0; $j = &$i; while ($j < 3) { echo $i++, --$j, $j += 2, ' '; if ($i > 5) break; } echo "\n";
$name1 = 'x'; $alias = &$name1; echo "a{$alias}b$name1 ", "\n"; $alias ??= 'no'; $name1 = null; $alias ??= 'filled'; echo $name1, "\n";
[$p, $q] = [1, 2]; $r = &$p; [$p, $q] = [$q, $p]; echo $p, $q, $r, "\n";
