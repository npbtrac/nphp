<?php
// `$GLOBALS` beside variables used with `&`.
$z = 1;
$a = 1; $b = &$a; $GLOBALS['a'] = 5; echo $a, $b, "\n"; $GLOBALS['b'] += 2; echo $a, $GLOBALS['b'], isset($GLOBALS['a']) ? 'y' : 'n', "\n"; $GLOBALS['c'] = 3; echo $c, "\n"; unset($GLOBALS['b']); $a = 9; echo $GLOBALS['b'] ?? 'gone', "\n";
$a = [1]; $b = &$a; $GLOBALS['a'][] = 2; $GLOBALS['b'][5]['x'] = 2; echo count($a), "\n"; unset($GLOBALS['a'][5]); echo count($b), "\n"; foreach ($GLOBALS['a'] as $v) { echo $v; }
function read_twice() { return $GLOBALS['z']; } $a = 1; $b = &$a; echo read_twice(), "\n";
function change_globals($key)
{
    $GLOBALS['first'] = 2;
    $GLOBALS['second']++;
    $GLOBALS['list'][] = $GLOBALS['first'];
    $GLOBALS['same'][0] .= 'x';
    $GLOBALS[$key] .= '!';
    unset($GLOBALS['third']);
    return isset($GLOBALS['third']) ? 'set' : 'gone';
}
$first = 1; $second = &$first; $list = [1]; $same = &$list; $text = 't'; $third = &$text;
echo "\n", change_globals('text'), $first, $second, count($list), $same[0], $list[1], $text, "\n";
for ($i = 0; $i < 3; $i++) { change_globals('text'); $second += $i; }
echo $first, $second, count($list), $same[0], $list[1], $text, "\n";
function use_inside() { change_globals('text'); $own = &$GLOBALS_NAME; $own = 5; return $GLOBALS['second'] + $own; }
echo use_inside(), $first, "\n";
function bump_value(&$value) { $value++; $GLOBALS['given'] = 7; $value++; }
$given = 1; bump_value($given); echo $given, "\n";
