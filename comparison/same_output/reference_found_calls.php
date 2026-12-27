<?php
// Calls that find their function while the script runs: whether a variable
// is given by reference is that function's to say.
function show_message($level, $text, $file, $line)
{
    echo "[$level] $text, line $line\n";
    return true;
}
set_error_handler('show_message');
function change_first(&$p, $q = 1, &$r = 2) { $p .= "x"; $r++; return "$p $q $r "; }
function keep_first($p = 5, $q = 1) { $p .= "k"; return $p; }
function change_second(int $u, &$p = 0) { $p++; return $u; }
$a = 1; $b = 3; $n = count([1]) > 5 ? "keep_first" : "change_first"; $m = count([1]) > 5 ? "change_first" : "keep_first"; $k = count([1]) > 5 ? "keep_first" : "change_second";
echo $n($a); echo "$a $b\n";
echo $m($a); echo "$a $b\n";
echo $k(2, $b), $m($b, $a); echo "$a $b\n";
echo $n($a, $b, $b); echo "$a $b\n";
echo $n(keep_first()); echo "$a $b\n";
echo $n($m($a)); echo "$a $b\n";
echo $n($n($a)); echo "$a $b\n";
echo $n($none), $none, $m($nothing), $nothing; echo "$a $b\n";
echo call_user_func('change_first', $a); echo "$a $b\n";
echo call_user_func($n, $a, 2, $b), call_user_func($m, $a), call_user_func($k, 4, $b); echo "$a $b\n";
echo call_user_func('keep_first', $a); echo "$a $b\n";
echo call_user_func($n, keep_first()); echo "$a $b\n";
echo @$n($a), @$n(keep_first()); echo "$a $b\n";
echo call_user_func($n, $undefined); echo "$a $b\n";
for ($i = 0; $i < 40; $i++) { $s = $i % 2 ? 'change_first' : 'keep_first'; $s($a, $b); $s($b); } echo $a, $b; echo "$a $b\n";
for ($i = 0; $i < 20000; $i++) {
    $list = [$i, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18];
    $k(1, $i);
    $k(2, keep_first($i));
    call_user_func($n, 'text');
    if ($i === 3) {
        set_error_handler(null);
        error_reporting(0);
    }
}
echo $i, "\n";

// The function a variable names changes where a call gets the variable
// itself.
function count_up(&$given_number) { $given_number++; return $given_number; }
function keep_number($given_number) { return $given_number; }
function choose_count(&$chosen_name) { $chosen_name = 'count_up'; }
function choose_inside() {
    $inner_name = 'keep_number';
    $inner_number = 5;
    choose_count($inner_name);
    return $inner_name($inner_number) + $inner_number;
}
$counted_number = 1;
$first_name = $second_name = $third_name = $fourth_name = 'keep_number';
$choosing_name = 'choose_count';
$choosing_items = ['choose_count'];
echo $first_name($counted_number), $counted_number, "\n";
choose_count($first_name);
echo $first_name($counted_number), $counted_number, "\n";
$choosing_name($second_name);
echo $second_name($counted_number), $counted_number, "\n";
choose_count(chosen_name: $third_name);
echo $third_name($counted_number), $counted_number, "\n";
$choosing_items[0]($fourth_name);
echo $fourth_name($counted_number), $counted_number, "\n", choose_inside(), "\n";
$closure_items = [fn($given_number) => $given_number];
choose_count($closure_items[0]);
echo $closure_items[0]($counted_number), $counted_number, "\n";
$sixth_name = 'keep_number';
$name_of_name = 'sixth_name';
choose_count($$name_of_name);
echo $sixth_name($counted_number), $counted_number, "\n";
