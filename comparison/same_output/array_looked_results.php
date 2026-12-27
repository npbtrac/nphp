<?php
// Epic 21, story 1: results of the functions on arrays that are only looked
// into, which nphp does not make, and those it has to make after all: a key
// that is not there, a key of another type, a source it can't answer from, a
// variable that changes in between, and arrays written in the script.
function show_value($v) {
    if ($v === null) { echo 'null'; }
    elseif ($v === true) { echo 'true'; }
    elseif ($v === false) { echo 'false'; }
    elseif ($v === (array) $v) {
        echo '[';
        foreach ($v as $k => $x) { echo $k === (int) $k ? $k : "'$k'", '=>'; show_value($x); echo ','; }
        echo ']';
    }
    elseif ($v === (int) $v) { echo $v; }
    elseif ($v === (string) $v) { echo "'$v'"; }
    else { echo 'float ', $v; }
}
function show_line($v) { show_value($v); echo "\n"; }

function look_keys($a, $k, $n) {
    $keys = array_keys($a);
    $first = $keys[$k];
    $total = count($keys);
    echo $total, ' ', $keys[0], ' ', $keys['1'], "\n";
    show_line($first);
    $found = array_keys($a, $n);
    echo count($found), ' ', count(array_keys($a, $n, true)), ' ', count(array_keys($a)), "\n";
}
look_keys([5, 6, 7], 2, 6);
look_keys(['a' => 5, 'b' => '5', 3 => null, 'a long key of the array' => 1.5], 3, 5);
look_keys(['x' => 1, 'y' => 2], 5, 'zz');
look_keys([4 => 1, 5 => 2, 9 => true], -1, 1);
look_keys([1, 2, 3], '2', '1');
look_keys([1, 2, 3], 1.7, null);
look_keys([1, 2, 3], true, [1]);
look_keys([], 0, 0);
$holes = [1, 2, 3, 4]; unset($holes[1]);
look_keys($holes, 2, 4);

function look_values($a, $k) {
    $values = array_values($a);
    show_line($values[$k]);
    $values_two = array_values($a);
    echo count($values_two), "\n";
    show_line($values_two[$k + 1]);
}
look_values(['a' => 1, 'b' => [1, 2], 'c' => 'text'], 1);
look_values([1, 2, 3], 3);
look_values([3 => 'x', 1 => 'y'], 0);
look_values($holes, 1);
$shared = 5; $with_reference = [1, &$shared, 3];
look_values($with_reference, 1);

function look_counts($a, $k) {
    $counts = array_count_values($a);
    $sum = array_sum($counts);
    show_line($counts[$k]);
    show_line($sum);
}
look_counts([1, 2, 2, 3, 2], 2);
look_counts([1, 2, 2, 3, 2], '2');
look_counts([1, 2, 2, 3, 2], 7);
look_counts(['a', 'b', 'a'], 'a');
look_counts(['a', 'b', 'a'], 'c');
look_counts(['a', '5', 5, 'a longer string of text'], 5);
look_counts(['a', 'a longer string of text', 'a longer string of text'], 'a longer string of text');
look_counts(['a', 1.5, null, true], 'a');
look_counts([], 'a');
look_counts([0, 0, 1], 0);
look_counts([0, 0, 1], 0.0);
look_counts([0, 0, 1], null);

function look_columns($rows, $k, $id) {
    $names = array_column($rows, 'name');
    show_line(count($names));
    show_line($names[$k]);
    $by_id = array_column($rows, 'name', 'id');
    show_line($by_id[$id]);
    $whole = array_column($rows, null, 'id');
    show_line($whole[$id]);
}
look_columns([['id' => 1, 'name' => 'x'], ['id' => 2, 'name' => 'y'], ['id' => 1, 'name' => 'z']], 1, 1);
look_columns([['id' => 'r1', 'name' => 'x'], ['id' => 'r2', 'name' => null], ['id' => 'r1', 'name' => 'z']], 1, 'r2');
look_columns([['id' => 'r1', 'name' => 'x'], ['id' => 'r2'], ['id' => 'r3', 'name' => 'z']], 1, 'r3');
look_columns([['id' => 'r1', 'name' => 'x'], ['id' => 'r2'], ['id' => 'r3', 'name' => 'z']], 2, 'r2');
look_columns([['name' => 'x', 'id' => 5], ['id' => 6, 'name' => 'w'], ['name' => 'z'], 7, ['id' => 9.5, 'name' => 'f']], 1, 7);
look_columns([['name' => 'x', 'id' => 5], ['id' => 6, 'name' => 'w'], ['name' => 'z'], 7, ['id' => 9.5, 'name' => 'f']], 0, 9);
look_columns([['id' => 'a longer id of a row', 'name' => 'x'], ['id' => 'b', 'name' => 'y']], 1, 'a longer id of a row');
look_columns([], 0, 0);
$name = 'n'; $row = ['id' => 1, 'name' => &$name];
look_columns([$row, ['id' => 2, 'name' => 'y']], 0, 1);
look_columns([&$row, ['id' => 2, 'name' => 'y']], 0, 1);
look_columns([1, 2], 0, 1);

function look_ranges($a, $b, $s, $k) {
    $range = range($a, $b, $s);
    show_line(count($range));
    show_line($range[$k]);
    show_line($range[count($range) - 1]);
}
look_ranges(1, 10, 1, 3);
look_ranges(10, 1, 3, 2);
look_ranges(-5, 5, 2, 0);
look_ranges(5, 5, 1, 0);
look_ranges(1, 3, 0.5, 3);
look_ranges(3, 1, 0.5, 1);
look_ranges(1, 3, 2.0, 1);
look_ranges('a', 'e', 1, 2);
look_ranges('e', 'a', 2, 1);
look_ranges('Z', 'a', 1, 3);
look_ranges('1', '3', 1, 1);
look_ranges('a', 5, 1, 1);
look_ranges(1.5, 4, 1, 1);
look_ranges(1, 100000, 1, 99999);
look_ranges(1, 5000000000, 1000000000, 2);
look_ranges(0, 40000, 20000, 1);
look_ranges(1, 5, 1, 5);
look_ranges(1, 5, 1, 'x');
function look_plain($a, $k) {
    $range = range($a, $a + 5);
    $half = range($a, $a + 2, 0.5);
    $tenth = range($a, $a + 2, 0.1);
    $large = range($a, $a + 1000, 1e2);
    $letters = range('c', 'k');
    echo $range[$k], ' ', $range[$k + 1], ' ', count($range), ' ', $half[$k], ' ', count($half), ' ', $tenth[$k], ' ', count($tenth), ' ', $letters[$k], $letters[8], ' ', $large[$k], "\n";
}
look_plain(3, 2);
look_plain(-3, 4);
look_plain('7', 1);
look_plain(2.5, 1);
look_plain('5 apples', 9);

function look_written($p, $q, $n) {
    $n = rand($n, $n);
    $pair = [$p, 0, $q];
    show_line(array_first($pair)); show_line(array_last($pair));
    $keys = array_key_first($pair) + array_key_last($pair) + count($pair);
    show_line($keys); 
    echo array_is_list($pair) ? 'list' : 'table', "\n";
    $named = [$n => $p, 'last' => $q];
    echo array_key_first($named), ' ', array_key_last($named), ' ', array_first($named), array_last($named), array_is_list($named) ? 'list' : 'table', ' ', $named['last'], "\n";
    $one = [$n => $p];
    echo array_is_list($one) ? 'list' : 'table', ' ', array_key_first($one), "\n";
    $mixed = ['5' => 1, 5 => 2, '6' => $p];
    echo count($mixed), array_first($mixed), array_key_last($mixed), "\n";
    $spread = [...$pair, 'x' => 1];
    echo count($spread), array_key_last($spread), "\n";
    $places = [3 => $p, $q];
    echo array_key_last($places), "\n";
}
look_written('p', 'q', 0);
look_written(1, 2.5, 7);

function look_changed($a) {
    $keys = array_keys($a);
    $a['new'] = 1;
    echo count($keys), $keys[0], "\n";
    $keys = array_keys($a);
    $k = 1;
    $first = $keys[$k];
    $keys[] = 'more';
    echo count($keys), $first, "\n";
    $values = array_values($a);
    $a = 5;
    echo $values[0], $a, "\n";
    $range = range(1, 3);
    foreach ([1, 2] as $i) { echo $range[$i]; }
    echo count($range), "\n";
    if ($k) { $late = range(1, 4); }
    echo $late[3], "\n";
    $again = range(1, 4); $again = $again[2]; echo $again, "\n";
    $twice = range(5, 7); echo $twice[0]; $twice = range(8, 9); echo $twice[1], count($twice), "\n";
    $empty = range(1, 2); echo $empty[5] ?? 'none', isset($empty[1]) ? 'set' : 'unset', "\n";
    return $twice[0];
}
echo look_changed(['q' => 1, 'r' => 2]), "\n";
function look_unset() {
    $keys = array_keys([3 => 1]);
    echo $keys[$missing], "\n";
    $range = range($nothing, 3);
    echo $range[1], count($range), "\n";
    echo count(array_keys([1, 1, 2], $absent)), "\n";
    $deep = array_values([[1, 2], [3, 4]]);
    echo $deep[1][0], $deep[$deep[0][0]][1], "\n";
    static $calls = 0; $calls++;
    $rows = [['a' => 1], ['a' => 2]];
    $rows[] = ['a' => $calls];
    $as = array_column($rows, 'a');
    return $as[2] + count($as);
}
echo look_unset(), look_unset(), "\n";
set_error_handler(function_exists('note_error') ? 'note_error' : null);
function note_error($level, $message, $file, $line) {
    global $top_list; $top_list = ['changed'];
    echo "handler: $message line $line\n"; return true;
}
set_error_handler('note_error');
$top_list = [1, 2, 3];
$top_values = array_values($top_list);
echo $top_values[7], ' ', $top_values[0], ' ', count($top_values), "\n";
$other_list = ['a' => 1, 'b' => 2];
$other_keys = array_keys($other_list);
echo $other_keys[9], $other_keys[1], "\n";
restore_error_handler();
for ($i = 0; $i < 3; $i++) {
    $n = rand(5, 5);
    $r = range($n, $n + $i + 1);
    $t = $r[$i] + count($r);
    $c = array_count_values([$n, $n, $i]);
    $t += $c[$n] + array_sum($c);
    echo $t, ' ';
}
echo "\n";
echo array_keys(5)[0];
