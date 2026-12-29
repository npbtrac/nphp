<?php
// Epic 21, story 2: the functions that build a new array from others, on
// values of every type: what each gives, with the key its next value gets,
// and its warnings, at the top of the file and in a function.
function show_one($v, $d) {
    $p = '';
    for ($i = 0; $i < $d; $i++) { $p .= ' '; }
    if ($v === null) { echo $p, "null\n"; }
    elseif ($v === true) { echo $p, "true\n"; }
    elseif ($v === false) { echo $p, "false\n"; }
    elseif ($v !== $v) { echo $p, "float NAN\n"; }
    elseif ($v === (array) $v) {
        echo $p, "array\n";
        foreach ($v as $k => $x) { echo $p, $k === (int) $k ? 'int ' : 'string ', $k, " =>\n"; show_one($x, $d + 2); }
        // The key the next value gets.
        $v[] = 1;
        foreach ($v as $k => $x) {}
        echo $p, 'next ', $k, "\n";
    }
    elseif ($v === (int) $v) { echo $p, 'int ', $v, "\n"; }
    elseif ($v === (string) $v) { echo $p, 'string ', $v, "\n"; }
    else { echo $p, 'float ', $v, "\n"; }
}
function show(...$values) { foreach ($values as $v) { show_one($v, 0); } }

$x = 5;
$r = [1,&$x, 'a' => 3];
show(array_merge([1, 2], [3, 'a' => 4], ['a' => 5, 7 => 6]));
show(array_merge());
show(array_merge([5 => 1, 6 => 2]));
show(array_merge($r, [9]));
show(array_merge([], ['x' => 1]));
show(array_merge([3 => 4], []));
show(array_merge_recursive(['a' => 1, 'b' => ['x' => 1], 5 => 1, 'n' => null], ['a' => 2, 'b' => ['x' => 2, 3], 5 => 2, 'n' => [7]], ['a' => [8]]));
show(array_replace([1, 2, 3], [1 => 'b', 5 => 'z'], ['q' => 1]));
show(array_replace_recursive(['a' => [1, 2, ['k' => 1]], 'b' => 2], ['a' => [1 => 9, 2 => ['k' => [3]]], 'b' => [1]]));
show(array_combine(['a', '5', 3.5, true, null], [1, 2, 3, 4, 5]));
show(array_fill(3, 2, 'x'));
show(array_fill(-3, 4, [1]));
show(array_fill(5, 0, 1));
show(array_fill_keys(['a', 5, '5', 1.5], 0));
show(array_pad([1, 2], 5, 0));
show(array_pad(['a' => 1, 5 => 2], -4, 'p'));
show(array_pad([4 => 1], 1, 2));
show(array_flip(['a', 1, '1', 'x' => 'b', 1.5, null]));
show(array_slice([1, 2, 3, 4, 5], 1, 3));
show(array_slice([1, 2, 3, 4, 5], -3, 2, true));
show(array_slice(['a' => 1, 5 => 2, 6 => 3], 1));
show(array_slice([1, 2, 3], 0, -1));
show(array_chunk([1, 2, 3, 4, 5], 2));
show(array_chunk(['a' => 1, 'b' => 2, 3], 2, true));
show(array_reverse(['a' => 1, 2, 3]));
show(array_reverse([1, 2, 3], true));
show(array_unique([1, '1', 2, 2.0, 'a', 'a', null, '', false]));
show(array_unique([4, "4", 3, "3a", 3, "a", "b", "a"], SORT_REGULAR));
show(array_unique([4, "4", 3, "3a", 3, "a", "b", "a"], SORT_NUMERIC));
show(array_unique(['a', 'A', 'b', 'B'], SORT_STRING|SORT_FLAG_CASE));
show(array_unique(['img1', 'img01', 'IMG1'], SORT_NATURAL|SORT_FLAG_CASE));
show(array_change_key_case(['Ab' => 1, 'aB' => 2, 5 => 3]));
show(array_change_key_case(['Ab' => 1, 'aB' => 2, 5 => 3], CASE_UPPER));
show(array_slice(array:[1, 2, 3, 4], offset:1, preserve_keys:true));
$f = 'array_merge';
show($f([1], [2], [3], [4], [5]));
show(call_user_func_array('array_merge', [[1], [2]]));
show(array_merge(...[[1, 2], [3]]));
show(array_merge([1], [2], [3], [4], ['z' => 5]));
echo count(array_merge([1], [2])), array_merge([4], [5])[1], "\n";
show(array_unique([[1], [2]]));
$b = [0, 1, 10];
$c = [2 => 5];
$r = &$c[2];
$q = array_replace($b, $c, $b);
echo $c[2], $q[2], "\n";
$q = array_replace($b, $c);
$r = 77;
echo $q[2], "\n";
$q = array_combine(['a', 'a'], [&$r, 3]);
echo $r, "\n";
$q = array_change_key_case(['a' => &$r, 'A' => 4]);
echo $r, "\n";

function build_all() {
    $x = 5;
    $r = [1,&$x, 'a' => 3];
    show(array_merge([1, 2], [3, 'a' => 4], ['a' => 5, 7 => 6]));
    show(array_merge());
    show(array_merge([5 => 1, 6 => 2]));
    show(array_merge($r, [9]));
    show(array_merge([], ['x' => 1]));
    show(array_merge([3 => 4], []));
    show(array_merge_recursive(['a' => 1, 'b' => ['x' => 1], 5 => 1, 'n' => null], ['a' => 2, 'b' => ['x' => 2, 3], 5 => 2, 'n' => [7]], ['a' => [8]]));
    show(array_replace([1, 2, 3], [1 => 'b', 5 => 'z'], ['q' => 1]));
    show(array_replace_recursive(['a' => [1, 2, ['k' => 1]], 'b' => 2], ['a' => [1 => 9, 2 => ['k' => [3]]], 'b' => [1]]));
    show(array_combine(['a', '5', 3.5, true, null], [1, 2, 3, 4, 5]));
    show(array_fill(3, 2, 'x'));
    show(array_fill(-3, 4, [1]));
    show(array_fill(5, 0, 1));
    show(array_fill_keys(['a', 5, '5', 1.5], 0));
    show(array_pad([1, 2], 5, 0));
    show(array_pad(['a' => 1, 5 => 2], -4, 'p'));
    show(array_pad([4 => 1], 1, 2));
    show(array_flip(['a', 1, '1', 'x' => 'b', 1.5, null]));
    show(array_slice([1, 2, 3, 4, 5], 1, 3));
    show(array_slice([1, 2, 3, 4, 5], -3, 2, true));
    show(array_slice(['a' => 1, 5 => 2, 6 => 3], 1));
    show(array_slice([1, 2, 3], 0, -1));
    show(array_chunk([1, 2, 3, 4, 5], 2));
    show(array_chunk(['a' => 1, 'b' => 2, 3], 2, true));
    show(array_reverse(['a' => 1, 2, 3]));
    show(array_reverse([1, 2, 3], true));
    show(array_unique([1, '1', 2, 2.0, 'a', 'a', null, '', false]));
    show(array_unique([4, "4", 3, "3a", 3, "a", "b", "a"], SORT_REGULAR));
    show(array_unique([4, "4", 3, "3a", 3, "a", "b", "a"], SORT_NUMERIC));
    show(array_unique(['a', 'A', 'b', 'B'], SORT_STRING|SORT_FLAG_CASE));
    show(array_unique(['img1', 'img01', 'IMG1'], SORT_NATURAL|SORT_FLAG_CASE));
    show(array_change_key_case(['Ab' => 1, 'aB' => 2, 5 => 3]));
    show(array_change_key_case(['Ab' => 1, 'aB' => 2, 5 => 3], CASE_UPPER));
    show(array_slice(array:[1, 2, 3, 4], offset:1, preserve_keys:true));
    $f = 'array_merge';
    show($f([1], [2], [3], [4], [5]));
    show(call_user_func_array('array_merge', [[1], [2]]));
    show(array_merge(...[[1, 2], [3]]));
    show(array_merge([1], [2], [3], [4], ['z' => 5]));
    echo count(array_merge([1], [2])), array_merge([4], [5])[1], "\n";
    show(array_unique([[1], [2]]));
    $b = [0, 1, 10];
    $c = [2 => 5];
    $r = &$c[2];
    $q = array_replace($b, $c, $b);
    echo $c[2], $q[2], "\n";
    $q = array_replace($b, $c);
    $r = 77;
    echo $q[2], "\n";
    $q = array_combine(['a', 'a'], [&$r, 3]);
    echo $r, "\n";
    $q = array_change_key_case(['a' => &$r, 'A' => 4]);
    echo $r, "\n";
}
build_all();
