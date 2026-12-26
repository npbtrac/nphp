<?php
// Epic 21, story 1: the functions that look into an array, given arrays whose
// elements are references, results given to a variable others share, and
// arrays a loop by reference goes over (epic 19).
function show($v, $d = 0) {
    if ($v === (array)$v) {
        echo '[';
        foreach ($v as $k => $x) { echo $k === (string)$k ? "'$k'" : $k, '=>'; show($x, $d + 1); echo ','; }
        echo ']';
    } elseif ($v === (string)$v) echo "'$v'";
    elseif (($v === true || $v === false)) echo $v ? 'true' : 'false';
    elseif ($v === null) echo 'null';
    elseif ($v === (float)$v) echo "f$v";
    else echo $v;
    if (!$d) echo "\n";
}
function work($n) {
    $a = $n + 3; $b = 'word' . $n; $c = 2.5; $r = [1, 2]; $k = 'id'; $u = true;
    $list = [5, &$a, 7]; $table = ['x' => &$b, 'y' => 'seven', 3 => &$a];
    show(array_sum($list)); show(array_product($list)); show(min($list)); show(max($list));
    show(in_array(3 + $n, $list)); show(array_search(3 + $n, $list, true)); show(in_array('word' . $n, $table, true));
    show(array_search('word' . $n, $table)); show(array_keys($list, 3 + $n)); show(array_keys($table));
    show(array_first($table)); show(array_last($table)); show(array_key_first($table)); show(array_key_last($list));
    show(array_is_list($list)); show(array_count_values($list)); show(array_count_values($table));
    $v = array_values($table); $a = 99; $b = 'new'; show($v); show($table); show($list);
    $v[0] = 'through'; show($b); show($table);
    $w = array_values($list); $w[1] = 55; show($a); show($list); show($w);
    // one use left
    $one = [1, 'k' => 2]; $q = &$one['k']; unset($q); $o = array_values($one); $o[1] = 9; show($one); show($o);
    // by reference arguments
    $la = &$list; show(array_sum($la)); $needle = 7; $ln = &$needle; show(in_array($ln, $la)); show(array_keys($la, $ln));
    $ka = 'x'; $kb = &$ka; show(array_key_exists($kb, $table)); show(key_exists($ka, $table));
    // result into a reference
    $res = [1, 2, 3]; $rr = &$res; $res = array_keys($table); show($rr); $rr = range(1, 4); show($res); $res = array_values($table); show($rr);
    // rows
    $row = ['id' => 1 + $n, 'name' => 'a']; $rows = [$row, &$row, ['id' => &$a, 'name' => &$b], ['name' => 'c']];
    show(array_column($rows, 'id')); show(array_column($rows, 'name', 'id')); show(array_column($rows, null, 'id')); show(array_column($rows, 'name', $k));
    $z = array_column($rows, null); $z[1]['id'] = 1000; show($row); $a = 5; show($z);
    $col = array_column($rows, 'id'); $a = 6; show($col);
    // loops by reference
    $nums = [1, 2, 3, 4]; foreach ($nums as &$num) { $num += $n; show(array_sum($nums)); $copy = array_values($nums); $num *= 2; } show($nums); show($copy); show(array_search($num, $nums)); show(array_last($nums)); show(max($nums)); unset($num); show(array_values($nums));
    $did = 0; foreach ($nums as $i => &$item) { if ($did++ < 1) $nums = array_keys($nums); $item = 7; } unset($item); show($nums);
    $big = range(1, 40); foreach ($big as &$bi) $bi += $n; show(array_sum($big)); show(max($big)); show(min($big)); show(in_array(20 + $n, $big)); show(in_array(40 + $n, $big)); show(array_search(40 + $n, $big, true)); unset($bi); show(array_sum($big));
    $texts = ['aa', 'bb', 'cc', 'dd', 'ee', 'ff', 'gg', 'hh', 'ii']; $tr = &$texts[4]; show(array_count_values($texts)); show(in_array('ee', $texts)); $tr = 'zz'; show(in_array('zz', $texts)); show(array_search('ii', $texts));
    $step = 2; $sr = &$step; $from = 1; $fr = &$from; show(range($from, 9, $step)); show(range($fr, $sr));
    $fl = [1.5, &$c, 3]; show(array_sum($fl)); show(array_product($fl)); show(max($fl));
    $mixed = [&$u, '5', null, &$r]; show(array_sum([&$u, '5', null])); show(in_array([1, 2], $mixed)); show(array_first([&$r])); $f = array_first([&$r]); $f[] = 3; show($r);
}
work(1); work(4);
$ga = [1, 2]; $gb = &$ga; $ga = array_keys($ga); show($gb); $GLOBALS['ga'] = array_values(['p' => 5]); show($gb); show(array_sum($GLOBALS['gb']));
function st() { static $s = [3, 4]; $s = array_values(['q' => array_sum($s), 'z' => 1]); global $ga; $ga = array_keys($s); return $s; } show(st()); show(st()); show($ga); show($gb);

// One element is a reference, at each place of lists that are looked at
// many places at a time.
function show_first(array $list, $held, $needle, int $place): void
{
    $list[$place] = &$held;
    $first = array_search($needle, $list);
    $exact = array_search($needle, $list, true);
    $keys = array_keys($list, $needle);
    $counts = array_count_values($list);
    if ($first !== $place || $exact !== $place || $keys !== [$place] || $counts[$needle] !== 1
        || !in_array($needle, $list) || !in_array($needle, $list, true)
        || in_array('none', $list, true) || count(array_keys($list, $needle, true)) !== 1
        || array_keys($list) !== array_keys(array_values($list)) || array_values($list)[$place] !== $needle) {
        echo "wrong at $place\n";
    }
    if ($needle === 700) {
        echo array_sum($list), ' ', max($list), ' ', min($list), ' ', array_product([$list[$place], 2]), ' ';
    }
    $held = 'changed';
    echo in_array($needle, $list) ? 'yes' : 'no', ' ', in_array('changed', $list) ? 'yes' : 'no', "\n";
}

for ($place = 0; $place < 40; $place++) {
    show_first(range(1, 40), 700, 700, $place);
    show_first(array_fill_texts(40, 'word'), 'found', 'found', $place);
    show_first(array_fill_texts(40, 'a longer word of number '), 'a longer word of all', 'a longer word of all', $place);
}

function array_fill_texts(int $count, string $start): array
{
    $texts = [];
    for ($index = 0; $index < $count; $index++) {
        $texts[] = $start . $index;
    }
    return $texts;
}
