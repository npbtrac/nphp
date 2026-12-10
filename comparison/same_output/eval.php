<?php
// eval, epic 15, story 5: code that exists only while the script runs.

// The ticket's examples.
function apply_rule($unit_price, $price_rule) {
    eval($price_rule);
    return $total_price;
}
echo apply_rule(4, '$total_price = $unit_price * 3;'), "\n";
eval('function double_price($net_price) { return $net_price * 2; }');
echo double_price(4), "\n";

// The scope's variables: read, changed, made, and found by name.
$first_count = 1;
eval('$second_count = $first_count + 1; $first_count++;');
echo $first_count, ' ', $second_count, "\n";
$target_name = 'made_by_name';
eval('$$target_name = "by name";');
echo $made_by_name, "\n";
function keep_local($own_text) {
    eval('$own_text = $own_text . "!"; $fresh_count = 4;');
    $fresh_name = 'fresh_count';
    echo $own_text, ' ', $fresh_count, ' ', $$fresh_name, "\n";
}
keep_local('local');
function count_down($step_count) {
    $step_label = 'step ' . $step_count;
    eval('$shown_label = $step_label . ";";');
    if ($step_count > 0) {
        count_down($step_count - 1);
    }
    echo $shown_label;
}
count_down(3);
echo "\n";

// Text after the closing tag, what eval gives, and eval inside eval.
eval('?>printed text <?php echo "then code\n";');
echo eval('echo "before "; return "given"; echo "never";'), "\n";
echo eval('return "joined " . 1.5;'), ' ', eval('return null;') === null, ' ', eval('') === false, "\n";
echo eval('return eval("return 7;") + 1;'), "\n";

// Functions: declared by the code, called from the script in any case
// and by name; the script's functions called from the code.
echo function_exists('declared_later') === false, ' ';
eval('function declared_later($v) { return $v * 2; }');
echo function_exists('DECLARED_LATER'), ' ', declared_later(2), ' ', Declared_Later(3), ' ', call_user_func('declared_later', 4), "\n";
$function_name = 'declared_later';
echo $function_name(5), "\n";
function make_twice($v) { return $v * 2; }
eval('function make_quad($v) { return make_twice(make_twice($v)); }');
echo make_quad(3), ' ', eval('return make_quad(1) + make_twice(1);'), "\n";
eval('function find_fib($n) { if ($n < 2) { return $n; } return find_fib($n - 1) + find_fib($n - 2); }');
echo find_fib(20), "\n";

// Output in order, across calls both ways.
function call_back() { echo 'o'; return eval('return echo_inner() . "i";'); }
echo 'a';
eval('echo "b"; function echo_inner() { echo "n"; return "r"; }');
echo call_back(), "e\n";

// Constants both make.
eval('define("EVAL_LIMIT", 5);');
echo EVAL_LIMIT, defined('EVAL_LIMIT'), "\n";
define('SCRIPT_UNIT', 'unit');
eval('echo SCRIPT_UNIT, constant("EVAL_LIMIT"), "\n";');

// Loops, in the code and around it.
$loop_total = 0;
eval('for ($j = 0; $j < 3; $j++) { $loop_total = $loop_total + $j; echo $j; }');
echo ' ', $loop_total, ' ', $j, "\n";
for ($k = 0; $k < 1000; $k++) {
    eval('$loop_total = $loop_total + 1;');
}
echo $loop_total, "\n";
