<?php
// Epic 21, story 1: the functions that look into an array, on values of
// every type: what each gives, with the next key of an array it makes, and
// its warnings, in a function and at the top of the file.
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

function look_0() {
    show(in_array(1, [1], null));
}
echo "-- 0\n";
look_0();
function look_1() {
    show(in_array("a", ["b"=>0]), in_array(null, [0]), in_array("1e1", ["10"]), in_array([1], [[1]]), in_array(NAN,[NAN]));
}
echo "-- 1\n";
look_1();
function look_2() {
    show(array_search(1, [0, "x"=>"1"]), array_search(5,[1]));
}
echo "-- 2\n";
look_2();
function look_3() {
    show(array_key_exists(null, ["" => 1]), array_key_exists(1.5, [1=>1]), array_key_exists(true, [1=>1]), array_key_exists("1", [1=>1]));
}
echo "-- 3\n";
look_3();
function look_4() {
    show(key_exists(null, ["" => 1]), key_exists(1.5, [1=>1]));
}
echo "-- 4\n";
look_4();
function look_5() {
    show(array_keys([1,"a"=>2,1], 1, true));
}
echo "-- 5\n";
look_5();
function look_6() {
    array_last([]);
}
echo "-- 6\n";
look_6();
function look_7() {
    show(array_count_values([1,"1",1.5,"a",true,null,[],"a"]));
}
echo "-- 7\n";
look_7();
function look_8() {
    show(array_sum([1,"2","3x","abc",[],null,true,1.5,"",NAN]));
}
echo "-- 8\n";
look_8();
function look_9() {
    show(array_product([1,"2","3x","abc",[],2]), array_product([]), array_product([PHP_INT_MAX, 2]));
}
echo "-- 9\n";
look_9();
function look_10() {
    show(array_sum(["1e3", " 5", "5 ", "0x1A", PHP_INT_MAX]));
}
echo "-- 10\n";
look_10();
function look_11() {
    show(array_column([["a"=>1],["a"=>2,"b"=>1.7]], "a", "b"));
}
echo "-- 11\n";
look_11();
function look_12() {
    show(array_column([["a"=>1],[3=>2,"b"=>true]], "3", "b"), array_column([[1,2],[3,4]], true), array_column([[1,2],[3,4]], 1.0));
}
echo "-- 12\n";
look_12();
function look_13() {
    show(array_column([[1,2],[3,4]], 1.5));
}
echo "-- 13\n";
look_13();
function look_14() {
    show(array_column([[1,2],[3,4]], null, 0));
}
echo "-- 14\n";
look_14();
function look_15() {
    range(1, null);
}
echo "-- 15\n";
look_15();
function look_16() {
    show(range(1, 2, "1"));
}
echo "-- 16\n";
look_16();
function look_17() {
    show(range("a", "c"), range("", 2), range("ab", "d"), range("a", 5), range(5, "a"), range("1", "3"), range("a", "e", 1.5));
}
echo "-- 17\n";
look_17();
function look_18() {
    show(range("1", "z"), range("5","5"), range(3,1,2), range(0,1,0.25), range("1.5", "3"), range(1,3,true), range(1, 4, 3.0));
}
echo "-- 18\n";
look_18();
function look_19() {
    show(call_user_func("array_key_exists", null, ["" => 1]));
}
echo "-- 19\n";
look_19();
function look_20() {
    show(call_user_func("in_array", 1, [1]), call_user_func_array("array_keys", [[1,2]]));
}
echo "-- 20\n";
look_20();
function look_21() {
    show(in_array(haystack: [1], needle: "1", strict: true), array_search(needle: 1, haystack: [5,1]), array_keys(array: [1,2,1], filter_value: 1), array_column(array: [["a"=>1,"b"=>2]], column_key: "a", index_key: "b"));
}
echo "-- 21\n";
look_21();
function look_22() {
    show(range($u, 3));
}
echo "-- 22\n";
look_22();
function look_23() {
    $n = "in_array"; show($n(1, [1, 2]), $n("x", []));
}
echo "-- 23\n";
look_23();
function look_24() {
    $n = "array_key_exists"; show($n(1.5, [1 => 1]));
}
echo "-- 24\n";
look_24();
function look_25() {
    $n = "RANGE"; show($n(1, 2, 0.5));
}
echo "-- 25\n";
look_25();
function look_26() {
    show(IN_ARRAY(1, [1]));
}
echo "-- 26\n";
look_26();
function look_27() {
    show(array_sum(...[[1, 2, 3]]), range(...[1, 3]), in_array(1, ...[[1], true]));
}
echo "-- 27\n";
look_27();
function look_28() {
    $a = [3, 1, 2]; show(in_array($a[0], $a), array_search($a[2], $a), array_values($a), $a); $a = array_values($a); show($a); $a = array_keys($a); show($a); $a = array_sum($a); show($a);
}
echo "-- 28\n";
look_28();
function look_29() {
    $a = [1, 2]; show(in_array($a = 5, [5, 1]), $a); $b = 1; show(in_array($b, [$b = 2]), $b); $c = [1, 2]; show(array_keys($c, $c = 1));
}
echo "-- 29\n";
look_29();
function look_30() {
    $x = 4; show(array_key_exists($x, [$x = 9])); $x = 0; show(array_key_exists($x, [$x = 9]));  $k = 1; show(key_exists($k, [$k = 0]));
}
echo "-- 30\n";
look_30();
function look_31() {
    $a = [1, 2, 3]; unset($a[1]); show(array_values($a), array_keys($a), array_is_list($a), array_key_last($a), array_first($a), array_last($a), array_key_first($a)); $a[] = 4; show($a);
}
echo "-- 31\n";
look_31();
function look_32() {
    $a = ["x" => 1, 5 => 2, "07" => 3]; show(array_keys($a), array_count_values(array_keys($a)));
}
echo "-- 32\n";
look_32();
function look_33() {
    show(array_count_values(["1", 1, "01", "a", "a", ""]), array_sum(["1", "2.5", "3 x", "y", null, true]), array_product(["2", 3.0]), array_product([]), array_sum([]));
}
echo "-- 33\n";
look_33();
function look_34() {
    show(array_sum([PHP_INT_MAX, 1]), array_product([PHP_INT_MAX, 2]), array_sum([PHP_INT_MAX, 1, -1]), array_sum([-0.0]), array_product([-1, 0.0]));
}
echo "-- 34\n";
look_34();
function look_35() {
    show(max(["a" => [1, 2], "b" => [1, 3]]), max("abc", 0), min(["x", 0, null]));
}
echo "-- 35\n";
look_35();
function look_36() {
    show(range("a", "e"), range("z", "w", 2), range("a", 5), range("1", "3"), range(0, 1, 0.25), range(3, 1), range(5, 5), range("A", "A"));
}
echo "-- 36\n";
look_36();
function look_37() {
    show(array_column([[1, 2], [3], 5, [7, 8]], 1), array_column([["i" => "x", "v" => 1], ["i" => 2.7, "v" => 3], ["v" => 4]], "v", "i"), array_column([["a" => 1], ["a" => 2]], null, "a"));
}
echo "-- 37\n";
look_37();
function look_38() {
    show(array_column([["a" => null, "k" => null], ["a" => true, "k" => true], ["a" => 1.0, "k" => "5"]], "a", "k"));
}
echo "-- 38\n";
look_38();
function look_39() {
    mt_srand(3); show(array_rand([1, 2, 3, 4, 5]), array_rand(["a" => 1, "b" => 2, "c" => 3], 2), array_rand([1, 2, 3], 3), rand());
}
echo "-- 39\n";
look_39();
function look_40() {
    mt_srand(5); $a = range(0, 200); unset($a[3], $a[7]); show(array_rand($a, 5), array_rand($a, 150)[149], array_rand($a), mt_rand());  for ($i = 10; $i < 190; $i++) unset($a[$i]); show(array_rand($a), array_rand($a, 2), mt_rand());
}
echo "-- 40\n";
look_40();
function look_41() {
    $a = [1, 2, 3]; next($a); $b = array_values($a); show(current($b), key($b)); $c = array_keys($a); show(current($c)); $r = range(1, 4); next($r); show(next($r));
}
echo "-- 41\n";
look_41();
function look_42() {
    foreach (range(1, 3) as $v) show($v); foreach (array_keys(["a" => 1, "b" => 2]) as $i => $v) show($i, $v); foreach (array_values(["a" => [1]]) as [$q]) show($q);
}
echo "-- 42\n";
look_42();
function look_43() {
    show(function_exists("array_keys"), is_callable("range"), function_exists("array_flip"), function_exists("In_Array"));
}
echo "-- 43\n";
look_43();
function look_44() {
    $s = "3"; $a = ["3" => "z"]; show(array_key_exists($s, $a), array_key_exists("03", $a), array_key_exists(3.0, $a), array_key_exists(false, [0 => 1]), array_key_exists(-0.0, [1]), array_key_exists(1e30, [1]), array_key_exists(NAN, [1]));
}
echo "-- 44\n";
look_44();
function look_45() {
    show(in_array("abc", ["ABC", "abc"]), in_array("abc", ["abcd", "ab"], true), in_array(0, ["a", ""]), in_array("", [null]), in_array(null, [false]), in_array("a", [0]), in_array([1, "a" => 2], [["a" => 2, 0 => 1]]), in_array([1, "a" => 2], [["a" => 2, 0 => 1]], true));
}
echo "-- 45\n";
look_45();
function look_46() {
    show(array_search(1.0, [0, 1]), array_search(1.0, [0, 1], true), array_search("1", [true]), array_search(true, ["x" => "b"]), array_search("10", ["1e1", "k" => 10]), array_search("a", [null, "x" => "a"]));
}
echo "-- 46\n";
look_46();
function look_47() {
    show(array_is_list([]), array_is_list([1 => 1]), array_is_list([1, 2]), array_is_list(["a" => 1]), array_is_list([0 => 1, 2 => 2]), array_first([]), array_last([]), array_key_first([]), array_key_last([]));
}
echo "-- 47\n";
look_47();
function look_48() {
    $a = [0, 1, 2]; unset($a[2]); $a[] = 5; show(array_is_list($a), array_keys($a)); $b = [2 => 1, 1 => 2, 0 => 3]; show(array_is_list($b), array_values($b));
}
echo "-- 48\n";
look_48();
function look_49() {
    $big = "abcdefghijklmnopqrstuvwxyz0123456789"; $big .= $big; $a = [$big => 1, "s" => $big]; show(array_keys($a), array_search($big, $a), in_array($big, $a, true), array_values($a), array_first(array_keys($a)), array_count_values([$big, $big]));
}
echo "-- 49\n";
look_49();
function look_50() {
    function g($a) { return array_sum($a); } show(g([1, 2])); function h2(array $a, $n) { return in_array($n, $a) ? array_search($n, $a) : -1; } show(h2([5, 6], 6), h2([], 1)); function k($a) { return array_keys($a); } $z = k([5, 6]); $z[] = 1; show($z);
}
echo "-- 50\n";
look_50();
function look_51() {
    @array_sum([1, []]); show(@array_key_exists(null, [])); show(array_sum([[], 1]) + 1);
}
echo "-- 51\n";
look_51();
function look_52() {
    $t = 0; for ($i = 0; $i < 300; $i++) { $l = range($i, $i + 3); $t += array_sum($l) + array_product([1, $i]) + count(array_keys($l)) + (in_array($i, $l) ? 1 : 0) + array_last($l) + array_first($l); $l2 = array_values($l); $l2[] = $i; $t += count($l2) + count($l); } show($t);
}
echo "-- 52\n";
look_52();
function look_53() {
    $b = 1; show(in_array($b, [$b = 2]), array_search($b, [$b = 3]), in_array($b, [$b = 5], $b = 0));
}
echo "-- 53\n";
look_53();
function look_54() {
    $x = 0; show(array_key_exists($x, [$x = 9]));
}
echo "-- 54\n";
look_54();
function look_55() {
    $x = 4; show(array_key_exists($x, [$x = 0]));
}
echo "-- 55\n";
look_55();
function look_56() {
    $x = 0; show(array_key_exists($x, [7 => ($x = 9)]));
}
echo "-- 56\n";
look_56();
function look_57() {
    $x = 0; show(array_key_exists($x, $y = [$x = 9]));
}
echo "-- 57\n";
look_57();
function look_58() {
    $x = 0; show(key_exists($x, [$x = 9]));
}
echo "-- 58\n";
look_58();
function look_59() {
    show(range(-2, 2));
}
echo "-- 59\n";
look_59();
function look_60() {
    show(range(-2, 1));
}
echo "-- 60\n";
look_60();
function look_61() {
    show(range(-1, 0));
}
echo "-- 61\n";
look_61();
function look_62() {
    show([-2, -1]);
}
echo "-- 62\n";
look_62();
function look_63() {
    $n = 2; show(range(-2, $n));
}
echo "-- 63\n";
look_63();
function look_64() {
    show(array_key_exists($u, []));
}
echo "-- 64\n";
look_64();
function look_65() {
    show(array_key_exists(null, []));
}
echo "-- 65\n";
look_65();
function look_66() {
    $n = null; show(array_key_exists($n, []));
}
echo "-- 66\n";
look_66();
function look_67() {
    $n = null; $e = []; show(array_key_exists($n, $e));
}
echo "-- 67\n";
look_67();
function look_68() {
    $n = null; show(array_key_exists($n, [1]));
}
echo "-- 68\n";
look_68();
function look_69() {
    show(array_key_exists($u, [1]));
}
echo "-- 69\n";
look_69();
function look_70() {
    $e = [1]; show(array_key_exists($u, $e));
}
echo "-- 70\n";
look_70();
function look_71() {
    $e = [1]; show(array_key_exists(null, $e));
}
echo "-- 71\n";
look_71();
function look_72() {
    $n = 1.5; show(array_key_exists($n, []));
}
echo "-- 72\n";
look_72();

// The same at the top of the file.
echo "-- top 0\n";
show(in_array(1, [1], null));
echo "-- top 1\n";
show(in_array("a", ["b"=>0]), in_array(null, [0]), in_array("1e1", ["10"]), in_array([1], [[1]]), in_array(NAN,[NAN]));
echo "-- top 2\n";
show(array_search(1, [0, "x"=>"1"]), array_search(5,[1]));
echo "-- top 3\n";
show(array_key_exists(null, ["" => 1]), array_key_exists(1.5, [1=>1]), array_key_exists(true, [1=>1]), array_key_exists("1", [1=>1]));
echo "-- top 4\n";
show(key_exists(null, ["" => 1]), key_exists(1.5, [1=>1]));
echo "-- top 5\n";
show(array_keys([1,"a"=>2,1], 1, true));
echo "-- top 6\n";
array_last([]);
echo "-- top 7\n";
show(array_count_values([1,"1",1.5,"a",true,null,[],"a"]));
echo "-- top 8\n";
show(array_sum([1,"2","3x","abc",[],null,true,1.5,"",NAN]));
echo "-- top 9\n";
show(array_product([1,"2","3x","abc",[],2]), array_product([]), array_product([PHP_INT_MAX, 2]));
echo "-- top 10\n";
show(array_sum(["1e3", " 5", "5 ", "0x1A", PHP_INT_MAX]));
echo "-- top 11\n";
show(array_column([["a"=>1],["a"=>2,"b"=>1.7]], "a", "b"));
echo "-- top 12\n";
show(array_column([["a"=>1],[3=>2,"b"=>true]], "3", "b"), array_column([[1,2],[3,4]], true), array_column([[1,2],[3,4]], 1.0));
echo "-- top 13\n";
show(array_column([[1,2],[3,4]], 1.5));
echo "-- top 14\n";
show(array_column([[1,2],[3,4]], null, 0));
echo "-- top 15\n";
range(1, null);
echo "-- top 16\n";
show(range(1, 2, "1"));
echo "-- top 17\n";
show(range("a", "c"), range("", 2), range("ab", "d"), range("a", 5), range(5, "a"), range("1", "3"), range("a", "e", 1.5));
echo "-- top 18\n";
show(range("1", "z"), range("5","5"), range(3,1,2), range(0,1,0.25), range("1.5", "3"), range(1,3,true), range(1, 4, 3.0));
echo "-- top 19\n";
show(call_user_func("array_key_exists", null, ["" => 1]));
echo "-- top 20\n";
show(call_user_func("in_array", 1, [1]), call_user_func_array("array_keys", [[1,2]]));
echo "-- top 21\n";
show(in_array(haystack: [1], needle: "1", strict: true), array_search(needle: 1, haystack: [5,1]), array_keys(array: [1,2,1], filter_value: 1), array_column(array: [["a"=>1,"b"=>2]], column_key: "a", index_key: "b"));
echo "-- top 22\n";
show(range($u, 3));
echo "-- top 23\n";
$n = "in_array"; show($n(1, [1, 2]), $n("x", []));
echo "-- top 24\n";
$n = "array_key_exists"; show($n(1.5, [1 => 1]));
echo "-- top 25\n";
$n = "RANGE"; show($n(1, 2, 0.5));
echo "-- top 26\n";
show(IN_ARRAY(1, [1]));
echo "-- top 27\n";
show(array_sum(...[[1, 2, 3]]), range(...[1, 3]), in_array(1, ...[[1], true]));
echo "-- top 28\n";
$a = [3, 1, 2]; show(in_array($a[0], $a), array_search($a[2], $a), array_values($a), $a); $a = array_values($a); show($a); $a = array_keys($a); show($a); $a = array_sum($a); show($a);
echo "-- top 29\n";
$a = [1, 2]; show(in_array($a = 5, [5, 1]), $a); $b = 1; show(in_array($b, [$b = 2]), $b); $c = [1, 2]; show(array_keys($c, $c = 1));
echo "-- top 30\n";
$x = 4; show(array_key_exists($x, [$x = 9])); $x = 0; show(array_key_exists($x, [$x = 9]));  $k = 1; show(key_exists($k, [$k = 0]));
echo "-- top 31\n";
$a = [1, 2, 3]; unset($a[1]); show(array_values($a), array_keys($a), array_is_list($a), array_key_last($a), array_first($a), array_last($a), array_key_first($a)); $a[] = 4; show($a);
echo "-- top 32\n";
$a = ["x" => 1, 5 => 2, "07" => 3]; show(array_keys($a), array_count_values(array_keys($a)));
echo "-- top 33\n";
show(array_count_values(["1", 1, "01", "a", "a", ""]), array_sum(["1", "2.5", "3 x", "y", null, true]), array_product(["2", 3.0]), array_product([]), array_sum([]));
echo "-- top 34\n";
show(array_sum([PHP_INT_MAX, 1]), array_product([PHP_INT_MAX, 2]), array_sum([PHP_INT_MAX, 1, -1]), array_sum([-0.0]), array_product([-1, 0.0]));
echo "-- top 35\n";
show(max(["a" => [1, 2], "b" => [1, 3]]), max("abc", 0), min(["x", 0, null]));
echo "-- top 36\n";
show(range("a", "e"), range("z", "w", 2), range("a", 5), range("1", "3"), range(0, 1, 0.25), range(3, 1), range(5, 5), range("A", "A"));
echo "-- top 37\n";
show(array_column([[1, 2], [3], 5, [7, 8]], 1), array_column([["i" => "x", "v" => 1], ["i" => 2.7, "v" => 3], ["v" => 4]], "v", "i"), array_column([["a" => 1], ["a" => 2]], null, "a"));
echo "-- top 38\n";
show(array_column([["a" => null, "k" => null], ["a" => true, "k" => true], ["a" => 1.0, "k" => "5"]], "a", "k"));
echo "-- top 39\n";
mt_srand(3); show(array_rand([1, 2, 3, 4, 5]), array_rand(["a" => 1, "b" => 2, "c" => 3], 2), array_rand([1, 2, 3], 3), rand());
echo "-- top 40\n";
mt_srand(5); $a = range(0, 200); unset($a[3], $a[7]); show(array_rand($a, 5), array_rand($a, 150)[149], array_rand($a), mt_rand());  for ($i = 10; $i < 190; $i++) unset($a[$i]); show(array_rand($a), array_rand($a, 2), mt_rand());
echo "-- top 41\n";
$a = [1, 2, 3]; next($a); $b = array_values($a); show(current($b), key($b)); $c = array_keys($a); show(current($c)); $r = range(1, 4); next($r); show(next($r));
echo "-- top 42\n";
foreach (range(1, 3) as $v) show($v); foreach (array_keys(["a" => 1, "b" => 2]) as $i => $v) show($i, $v); foreach (array_values(["a" => [1]]) as [$q]) show($q);
echo "-- top 43\n";
show(function_exists("array_keys"), is_callable("range"), function_exists("array_flip"), function_exists("In_Array"));
echo "-- top 44\n";
$s = "3"; $a = ["3" => "z"]; show(array_key_exists($s, $a), array_key_exists("03", $a), array_key_exists(3.0, $a), array_key_exists(false, [0 => 1]), array_key_exists(-0.0, [1]), array_key_exists(1e30, [1]), array_key_exists(NAN, [1]));
echo "-- top 45\n";
show(in_array("abc", ["ABC", "abc"]), in_array("abc", ["abcd", "ab"], true), in_array(0, ["a", ""]), in_array("", [null]), in_array(null, [false]), in_array("a", [0]), in_array([1, "a" => 2], [["a" => 2, 0 => 1]]), in_array([1, "a" => 2], [["a" => 2, 0 => 1]], true));
echo "-- top 46\n";
show(array_search(1.0, [0, 1]), array_search(1.0, [0, 1], true), array_search("1", [true]), array_search(true, ["x" => "b"]), array_search("10", ["1e1", "k" => 10]), array_search("a", [null, "x" => "a"]));
echo "-- top 47\n";
show(array_is_list([]), array_is_list([1 => 1]), array_is_list([1, 2]), array_is_list(["a" => 1]), array_is_list([0 => 1, 2 => 2]), array_first([]), array_last([]), array_key_first([]), array_key_last([]));
echo "-- top 48\n";
$a = [0, 1, 2]; unset($a[2]); $a[] = 5; show(array_is_list($a), array_keys($a)); $b = [2 => 1, 1 => 2, 0 => 3]; show(array_is_list($b), array_values($b));
echo "-- top 49\n";
$big = "abcdefghijklmnopqrstuvwxyz0123456789"; $big .= $big; $a = [$big => 1, "s" => $big]; show(array_keys($a), array_search($big, $a), in_array($big, $a, true), array_values($a), array_first(array_keys($a)), array_count_values([$big, $big]));
echo "-- top 50\n";
@array_sum([1, []]); show(@array_key_exists(null, [])); show(array_sum([[], 1]) + 1);
echo "-- top 51\n";
$t = 0; for ($i = 0; $i < 300; $i++) { $l = range($i, $i + 3); $t += array_sum($l) + array_product([1, $i]) + count(array_keys($l)) + (in_array($i, $l) ? 1 : 0) + array_last($l) + array_first($l); $l2 = array_values($l); $l2[] = $i; $t += count($l2) + count($l); } show($t);
echo "-- top 52\n";
$b = 1; show(in_array($b, [$b = 2]), array_search($b, [$b = 3]), in_array($b, [$b = 5], $b = 0));
echo "-- top 53\n";
$x = 0; show(array_key_exists($x, [$x = 9]));
echo "-- top 54\n";
$x = 4; show(array_key_exists($x, [$x = 0]));
echo "-- top 55\n";
$x = 0; show(array_key_exists($x, [7 => ($x = 9)]));
echo "-- top 56\n";
$x = 0; show(array_key_exists($x, $y = [$x = 9]));
echo "-- top 57\n";
$x = 0; show(key_exists($x, [$x = 9]));
echo "-- top 58\n";
show(range(-2, 2));
echo "-- top 59\n";
show(range(-2, 1));
echo "-- top 60\n";
show(range(-1, 0));
echo "-- top 61\n";
show([-2, -1]);
echo "-- top 62\n";
$n = 2; show(range(-2, $n));
echo "-- top 63\n";
show(array_key_exists($u, []));
echo "-- top 64\n";
show(array_key_exists(null, []));
echo "-- top 65\n";
$n = null; show(array_key_exists($n, []));
echo "-- top 66\n";
$n = null; $e = []; show(array_key_exists($n, $e));
echo "-- top 67\n";
$n = null; show(array_key_exists($n, [1]));
echo "-- top 68\n";
show(array_key_exists($u, [1]));
echo "-- top 69\n";
$e = [1]; show(array_key_exists($u, $e));
echo "-- top 70\n";
$e = [1]; show(array_key_exists(null, $e));
echo "-- top 71\n";
$n = 1.5; show(array_key_exists($n, []));
