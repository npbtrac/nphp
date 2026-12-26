<?php
// Epic 21, story 1: the functions that look into an array, on arrays and
// values made at random once.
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

function try_0() {
    mt_srand(87);
    $a = [2];
    $b = [[PHP_INT_MAX - 1 => 10], NAN, PHP_INT_MAX];
    $c = [[0 => "a", "a" => 10, 100 => -1], "1e1", "abc", -1, ""];
    $x = "1 "; $y = "a"; $t = true; $n = 3;
    show(array_key_last($b));
    show(array_column([[0 => [7 => 1e30, 100 => false], 1 => -1, "v" => "1"], [1 => 1.5]], null, "id"));
    show(array_is_list(["" => INF, -3 => [2, 8, 2, 3, 0, 5, 8, 17, 19, 1, 16, 16, 1, 17, 10, 5, 18, 6, 0, 8, 19, 13, 13, 12, 13, 6, 19, 5, 15, 5, 2, 6, 18], 3 => "a"]));
    $x = "1e1"; $y = PHP_INT_MAX;
    show(array_sum([-0.0, "1", PHP_INT_MAX, 7, -0.0]));
    show(array_key_first($b));
    show(min($b));
    show(array_values($b));
    show(array_column($b, "w"));
    show(array_search(array_first($b), [10, "a long string of more than sixteen bytes", "5x", "1", "ABC"]));
    show(call_user_func("array_keys", $a));
    $b[] = "9223372036854775808";
    show(array_values($b));
    show(range(-5, "a", 0.5));
}
echo "-- 0\n";
try_0();
function try_1() {
    mt_srand(613);
    $a = [["w" => PHP_INT_MIN, 1 => 300], ["w" => "5x"], [1 => 2.0, "w" => "a long string of more than sixteen bytes", "v" => ["y", "a somewhat longer text 4"]], ["w" => "-5"], ["v" => "a long string of more than sixteen bytes", "w" => 7]];
    $b = ["y", "a somewhat longer text 2", "x", "a somewhat longer text 0", "x", "x"];
    $c = [[0 => NAN, 1 => "9223372036854775808"], ["v" => "1", 1 => [0 => 2.0, "5" => "-5"]], ["v" => "1e1", 1 => "9223372036854775808", 0 => "a"], [1 => "b", 0 => PHP_INT_MAX], ["w" => 0, 1 => INF]];
    $x = "a long string of more than sixteen bytes"; $y = 10; $t = 1; $n = 1;
    show(in_array(10, $a, true));
    $x = PHP_INT_MIN; $y = false;
    show(call_user_func("array_is_list", $b));
    show($c);
    show(array_last($b));
    show(in_array("1e1", $c, 1));
    show(range(-2, 20, $n));
    show(array_keys($b, $y));
    show(array_is_list($a));
    show(array_key_first($a));
    $b[] = -0.0;
    show($b);
    show(array_count_values($c));
    show(range(-2, 20));
}
echo "-- 1\n";
try_1();
function try_2() {
    mt_srand(791);
    $a = [5, "-5", [12, 4, 2, 3, 18, 13, 19, 1, 19, 17, 10, 7, 2, 2, 9, 10, 5, 17, 11, 8, 4, 13, 6, 4, 7, 8, 3, 15, 5, 6, 4, 13, 17, 7, 3, 6, 4, 6, 11, 7], [["v" => 7, "w" => 1e30, "id" => "b"]], "9223372036854775808"];
    $b = [17, 4, 18, 12, 5];
    $c = [1, 5, 8, 4, 6];
    $x = "abc"; $y = 5; $t = false; $n = 5;
    $c[] = false;
    $x = "01"; $y = 10;
    $b[] = "1 ";
    show(array_last([PHP_INT_MIN, 0, "-5", PHP_INT_MAX, "5x"]));
    show(array_keys(["x", "a somewhat longer text 1", "name 3", "y", "a somewhat longer text 4", "name 2", "name 2", "x", "a somewhat longer text 3", "name 4"]));
    show(array_key_last($b));
    show(range(10, 8));
    $c[] = NAN;
    show(array_column([PHP_INT_MIN], $x));
    show(array_count_values(["a long key with more than sixteen bytes" => ["a", [-3 => 1, "05" => 1.5]]]));
    show(array_first([2 => false, 7 => "ABC", "5" => " 1", "05" => true, "k1" => null]));
    show(array_is_list($c));
    show($c);
    show(array_last($a));
}
echo "-- 2\n";
try_2();
function try_3() {
    mt_srand(586);
    $a = [0 => -1];
    $b = [18, 14, 8, 16, 14, 4, 4, 2, 6, 18, 14, 1, 1, 14, 15, 0];
    $c = [];
    $x = ""; $y = "1e1"; $t = true; $n = 1;
    show($a);
    show(array_search(PHP_INT_MIN, $b, true));
    unset($b[2]);
    show(array_key_last($b));
    show(array_is_list($a));
    show(call_user_func("array_last", $a));
    eval('show(array_keys($b));');
    eval('show(min($b));');
    show(array_last($b));
    show(array_column($c, 0, $y));
    $x = NAN; $y = -0.0;
    $c[] = 10;
    eval('show(array_sum($c));');
    eval('show(array_keys($a));');
}
echo "-- 3\n";
try_3();
function try_4() {
    mt_srand(256);
    $a = [[0 => "10", 1 => 7]];
    $b = [[0 => 7, "w" => [], "id" => "a"], ["id" => "a long string of more than sixteen bytes"], ["id" => "abc", "v" => "a"], ["id" => "5x"], ["w" => 0, "id" => "abc"]];
    $c = [13, 10, 19, 14, 12];
    $x = 10; $y = ""; $t = 1; $n = 4;
    show(array_column($c, null));
    eval('show(array_rand($c));');
    show(array_key_last([["id" => 10], [1 => -1, 0 => [], "v" => "b"]]));
    show(array_first($c));
    $b[""] = 1e30;
    show(array_key_last([]));
    $c[] = PHP_INT_MAX;
    show(range("z", $n, 0.1));
    eval('show(min($b));');
    $b[-3] = "ABC";
    show(in_array($a[0] ?? 3, $a, null));
    show(array_column($b, 1, "id"));
    show($a);
    show($b);
}
echo "-- 4\n";
try_4();
function try_5() {
    mt_srand(348);
    $a = ["y", "x", "name 4", "name 0"];
    $b = [["v" => "5x", "w" => [["v" => "1"]]]];
    $c = [["w" => "01", "id" => "abc", 0 => "b"]];
    $x = 1; $y = "1"; $t = true; $n = 4;
    $a[100] = " 1";
    eval('show(array_search([1 => "1", 0 => ["a long string of more than sixteen bytes"], "5" => "-5"], $b, 1));');
    show(call_user_func("array_last", $a));
    show(array_keys($b, 10));
    unset($c["b"]);
    show(array_column($a, "id", $y));
    show($a);
    show(array_first($a));
    $b[""] = "a long string of more than sixteen bytes";
    show(array_sum([["v" => 2], [0 => 0, "w" => 5], [0 => 300, "id" => []], [0 => ["ABC"], 1 => -0.0], ["v" => PHP_INT_MIN], ["w" => "a long string of more than sixteen bytes", "v" => 7, 1 => NAN], [0 => 0], ["w" => "abc", "v" => "abc", "id" => "b"], ["w" => ["a somewhat longer text 1", "a somewhat longer text 2", "a somewhat longer text 1", "name 4"], "id" => 300], ["v" => "a long string of more than sixteen bytes", 0 => 2.0, 1 => 300], ["v" => NAN], ["w" => "abc", 0 => ["1 "]], [0 => true, "v" => 1.5], [1 => [], "v" => "1e1", "id" => 300], [0 => 7, 1 => ["x", "x"]], ["id" => "01", 1 => [12, 18, 0, 10, 7, 15, 1, 12, 7, 18, 5, 15, 1, 12, 5, 7, 4, 2, 9, 11, 7, 11, 7, 10, 1, 5, 15, 3, 10, 8, 9, 11, 5, 16, 6, 1, 19, 18, 16, 18]], ["id" => false]]));
    show(range(3, 20, 2));
    show(array_key_first($b));
    show(array_is_list([-3 => " 1", "b" => 7, 2 => "9223372036854775808", 3 => 2, "" => 1e30, "05" => ["ABC", "1"], 2 => 0, PHP_INT_MAX - 1 => null, 1 => "ABC", "05" => PHP_INT_MAX, 0 => "1 ", 3 => "a", "a" => "-5", "b" => "", -3 => PHP_INT_MIN, "a long key with more than sixteen bytes" => "b", "5" => "a"]));
    unset($b[0]);
}
echo "-- 5\n";
try_5();
function try_6() {
    mt_srand(778);
    $a = ["x", "a somewhat longer text 2"];
    $b = [PHP_INT_MIN];
    $c = ["y", "name 0", "x", "name 3"];
    $x = true; $y = 2.0; $t = true; $n = 1;
    show(range("z", "e", 1));
    show(range(-2, 0.5, 0.1));
    show($a);
    show(array_column([PHP_INT_MAX - 1 => ["10", "1"], PHP_INT_MAX - 1 => " 1", -3 => 2.0, 1 => 1.5, "05" => [[100 => null, "b" => "b"]], -3 => "9223372036854775808", 100 => 10, "a" => "5x"], 0));
    show($a);
    show(array_column($c, $x));
    show(array_keys([[], 1, [["01", "b"]], 10, 1e30, ["a" => "1", "5" => 7, 0 => 300], "1 ", [PHP_INT_MAX, "", true]]));
    show(in_array(false, $b));
    show(array_rand($a));
    show(range("z", 10));
    show(max($c));
    show($b);
    show(array_search(["10"], $c));
    show(key_exists(3, $a));
}
echo "-- 6\n";
try_6();
function try_7() {
    mt_srand(502);
    $a = [];
    $b = [["id" => "ABC", "w" => 10, "v" => "1 "], ["w" => [8, 7, 5, 6, 5, 12, 16, 17, 17, 17, 12, 18, 13, 1, 15, 3]], ["id" => ""], [0 => 0], ["w" => 1e30, 1 => -0.0]];
    $c = [1.5, "9223372036854775808", NAN, "a long string of more than sixteen bytes", NAN, 5, null, 1.5, "5x", "", NAN, 1.5, -0.0, "1e1", [[7 => PHP_INT_MAX, 0 => "b", "b" => "01"], 2, false], "-5", "10"];
    $x = "1.5"; $y = "abc"; $t = 1; $n = 5;
    show(array_product($a));
    show(range(0, "e"));
    show(array_keys($c, $y, true));
    show(array_values($b));
    show(max($c));
    show(array_sum($a));
    $a[] = PHP_INT_MIN;
    show(array_last($a));
    show(array_keys([[1 => "abc", 0 => "1e1", "v" => []], ["id" => 1.5], [1 => null, 0 => [["id" => PHP_INT_MAX, "v" => 7], ["id" => 2.0]]], ["v" => INF, "w" => PHP_INT_MIN, 1 => 1e30], ["id" => 1, 1 => 7, 0 => 1e30], [0 => [false, PHP_INT_MAX], "id" => 10, "v" => 2], ["v" => "1 ", 0 => 10], ["id" => 1.5]]));
    show(array_key_exists($y, $c));
    show(array_key_last($a));
    $x = "ABC"; $y = 5;
    show($a);
    show(array_product($b));
}
echo "-- 7\n";
try_7();
function try_8() {
    mt_srand(567);
    $a = [2 => "", 3 => [], 100 => "1e1"];
    $b = [false, 0, 0, 5, PHP_INT_MAX, 1, false, []];
    $c = [14, 10, 17, 19, 18, 11, 6, 4, 14, 9, 15, 3, 18, 11, 7, 12];
    $x = null; $y = "5x"; $t = true; $n = 1;
    $a["k1"] = "a long string of more than sixteen bytes";
    show($b);
    show(array_key_exists($x, []));
    show(array_keys($b, $y, null));
    show(call_user_func("array_key_first", $b));
    show(array_first($b));
    show(max($a));
    show(array_column(["1e1", 2.0, "5x", false, 7, "a", "abc", [], "1 ", ["y", "x"], " 1", "1 ", "b", 0, "a", "10", "1"], null, $y));
    $b[PHP_INT_MAX - 1] = 1.5;
    show(array_key_last($c));
    show(array_key_first($b));
    show(array_first(["b" => null, "" => 300]));
    show(range("a", 1.25));
    show(in_array(PHP_INT_MAX, $b));
}
echo "-- 8\n";
try_8();
function try_9() {
    mt_srand(651);
    $a = [["id" => 10, "w" => [8, 19, 12, 0, 17, 13, 3, 11, 0, 11, 6, 2, 13, 15, 18, 7, 4, 3, 5, 8, 2, 17, 10, 4, 0, 0, 19, 14, 12, 10, 4, 0, 14, 9, 15, 19, 3, 10, 6, 11]], [0 => "a long string of more than sixteen bytes", "id" => true]];
    $b = [true, 10, "01", [7, [], 1e30], NAN, [], INF, "10", "a", "abc", 1, 1, "1", 2.0, "1e1", PHP_INT_MAX, true];
    $c = ["5x"];
    $x = "1"; $y = "abc"; $t = false; $n = 1;
    eval('show(array_search([17, 12, 16, 19, 12, 0, 15, 5, 15, 12, 18, 19, 3, 9, 0, 4, 16, 0, 15, 2, 7, 12, 18, 11, 18, 15, 19, 13, 15, 0, 6, 13, 2, 2, 6, 14, 19, 3, 7, 0], [15, 12, 7, 2, 11]));');
    show(array_values(["x", "y", "y", "a somewhat longer text 2", "x", "a somewhat longer text 1", "x", "a somewhat longer text 1", "y", "y", "y", "a somewhat longer text 1", "x", "y", "name 2", "name 1", "x", "y", "x", "x", "y", "name 1", "name 1", "name 3", "name 0", "a somewhat longer text 2", "a somewhat longer text 4", "y", "y", "x", "y", "x", "x", "a somewhat longer text 3"]));
    $b["b"] = 10;
    eval('show(array_last($a));');
    show(array_keys($a, $y, 1));
    show(array_values($b));
    show(max($b));
    show($b);
    eval('show(array_sum([1.5]));');
    show(max($b));
    show(min($a));
    $b["a"] = -1;
    show(in_array(["name 4", "y"], [["id" => 1.5, "v" => [["v" => [INF]], [0 => INF, "id" => "1e1", "w" => []], ["v" => -0.0, 1 => "-5"]], 0 => 0]], false));
    show(key_exists($x, $a));
}
echo "-- 9\n";
try_9();
function try_10() {
    mt_srand(833);
    $a = ["a long key with more than sixteen bytes" => "a long string of more than sixteen bytes", "" => "1", -3 => "a", PHP_INT_MAX - 1 => "", "k1" => -1, 1 => 0, "" => "01", "k1" => 1];
    $b = [[-0.0, "1", "5x"]];
    $c = ["abc", "a long string of more than sixteen bytes", INF, 10, 5];
    $x = 2.0; $y = PHP_INT_MIN; $t = false; $n = 5;
    show(array_first($a));
    eval('show(array_values($b));');
    eval('show(array_key_last($b));');
    show(in_array($x, $a));
    $c[] = INF;
    $a[] = PHP_INT_MIN;
    show(array_sum($a));
    show(in_array("a", [3, 4, 2, 11, 6, 17, 13, 19, 13, 3, 5, 8, 7, 0, 11, 3]));
    show(array_is_list($a));
    show(array_last($b));
    $x = 0; $y = 0;
    eval('show(array_search("abc", $b, 1));');
    show(array_key_last(["y", "x"]));
    show(array_key_last([15, 0, 10, 19, 6, 9, 14, 3, 17, 16, 6, 18, 4, 15, 15, 14, 8, 10, 12, 10, 5, 4, 1, 16, 12, 10, 1, 19, 17, 13, 9, 12, 2]));
}
echo "-- 10\n";
try_10();
function try_11() {
    mt_srand(636);
    $a = [PHP_INT_MAX - 1 => "1 "];
    $b = [];
    $c = [[1 => 1e30], [1 => "5x", "id" => ""]];
    $x = "1"; $y = false; $t = false; $n = 3;
    show(array_key_exists(-0.0, $a));
    eval('show(array_key_last($a));');
    show(array_keys($b, -1, $t));
    unset($c[PHP_INT_MAX - 1]);
    show($a);
    show(in_array($a[0] ?? 3, $a, null));
    eval('show(max($a));');
    $x = "1.5"; $y = true;
    show(array_last($c));
    show(array_column(["05" => "-5", "b" => "1e1", 7 => 2], null, null));
    show(max([15, 2, 3, 17, 15, 2, 7, 17, 8, 10, 11, 8, 2, 10, 5, 15]));
    show(array_column($a, "id", null));
    show(max($a));
    show(array_keys($a, $x, null));
}
echo "-- 11\n";
try_11();
function try_12() {
    mt_srand(785);
    $a = [100 => "1 ", "5" => 300];
    $b = [NAN, "9223372036854775808", false, false, 0];
    $c = ["y", "name 0", "name 2", "a somewhat longer text 0", "name 0", "name 1", "a somewhat longer text 0", "name 4", "x", "x"];
    $x = 1e30; $y = 5; $t = true; $n = 3;
    show(in_array($a[0] ?? 3, [15, 4, 12, 10, 11, 4, 4, 19, 1, 16, 10, 11, 16, 18, 16, 4], null));
    show(array_key_exists(null, $b));
    show(array_search(-1, [0, -1, "", [["v" => "a", 0 => "1 ", "w" => [2.0, true]]], true], false));
    show(key_exists("k1", ["a somewhat longer text 3", "x", "y", "name 4", "x", "x", "name 0", "x", "name 4", "name 1", "a somewhat longer text 3", "a somewhat longer text 2", "y", "y", "x", "a somewhat longer text 4"]));
    show(array_product($a));
    show(array_column($b, null));
    show(array_product($a));
    show(in_array([17, 13, 9, 1, 15, 16, 16, 6, 7, 9, 13, 1, 16, 7, 14, 10], [["w" => ""]], true));
    show(array_last($c));
    show($b);
    show(array_rand([[0 => 10, 1 => "-5", "v" => "1e1"], ["w" => "b", "v" => [-0.0, false, INF], "id" => 0], ["id" => 7], ["v" => "abc", "w" => [1, INF, 7]], ["w" => INF], [1 => "-5"], ["v" => 1.5], [1 => " 1"]], 3));
    show($c);
    show(array_keys($c));
    show(array_is_list($b));
}
echo "-- 12\n";
try_12();
function try_13() {
    mt_srand(193);
    $a = [-3 => true, 0 => 2, "" => -0.0, 7 => "5x", "5" => INF];
    $b = ["01", " 1", NAN, "abc", true, -0.0, 1e30, " 1", PHP_INT_MAX, "a long string of more than sixteen bytes", 1, null, "a long string of more than sixteen bytes", 1.5, ["05" => 2.0, 2 => 1e30], 5, "9223372036854775808"];
    $c = [null, 1e30];
    $x = "01"; $y = false; $t = 1; $n = 4;
    $b[100] = "abc";
    show(array_key_last($b));
    show(key_exists("05", [0 => true, 2 => "-5", 2 => "10", "05" => "b", 0 => ["b" => "1"], "5" => "-5", 2 => "1.5", 1 => ["y", "a somewhat longer text 0", "a somewhat longer text 1", "x", "a somewhat longer text 2", "name 4"]]));
    show(array_key_first([["w" => "1 "], ["v" => "1e1"]]));
    show(array_is_list($a));
    show($b);
    show(min([PHP_INT_MIN, "1e1", "1.5"]));
    show(array_rand($c, 1));
    eval('show(range(6, 20));');
    show(array_column([1, -0.0, "", [3, 19, 17, 10, 12, 1, 1, 11, 16, 8, 15, 4, 9, 1, 0, 9, 13, 14, 14, 6, 9, 19, 7, 2, 18, 5, 9, 2, 7, 12, 1, 12, 15, 11, 17, 9, 9, 0, 4, 6, 5, 19, 18, 16, 19, 3, 15, 12, 4, 15, 15, 13, 2, 10, 9, 0, 13, 18, 2, 18, 6, 9, 4, 9, 12, 6, 15, 10, 11, 14], ["" => [["w" => 2.0], [0 => 1e30, 1 => -1]], 3 => 1e30, 1 => " 1"]], $x));
    show(array_sum($b));
    show(key_exists("1", [[1 => "5x"], ["w" => 0], ["id" => 0, 0 => "1e1", "w" => "1.5"], ["id" => -0.0, 1 => "ABC", "v" => 5], ["v" => 2, 1 => [10], "w" => "1e1"]]));
    show(array_key_first($c));
    show(array_key_first(["9223372036854775808"]));
}
echo "-- 13\n";
try_13();
