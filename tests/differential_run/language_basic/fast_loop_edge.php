<?php
// The edges of the VM's fast loop for ints, floats, bools and null: every
// case must give what the general instructions give.

echo "int overflow:\n";
$big_number = PHP_INT_MAX - 2;
for ($step_count = 0; $step_count < 4; $step_count++) {
    $big_number++;
    var_dump($big_number);
}
$small_number = PHP_INT_MIN + 1;
$small_number--;
var_dump($small_number);
$small_number--;
var_dump($small_number);
$sum_number = PHP_INT_MAX;
$sum_number += 1;
var_dump($sum_number);
$product_number = PHP_INT_MAX;
$product_number *= 2;
var_dump($product_number, PHP_INT_MAX - 1 + 1, PHP_INT_MIN - 1, 4611686018427387904 * 2);

echo "modulo:\n";
var_dump(PHP_INT_MIN % -1, -7 % 3, 7 % -3);
$int_min = PHP_INT_MIN;
$int_min %= -1;
var_dump($int_min);
foreach ([0, 2] as $divisor_number) {
    try {
        var_dump(10 % $divisor_number);
        $left_number = 9;
        $left_number %= $divisor_number;
        var_dump($left_number);
    } catch (DivisionByZeroError $caught_error) {
        echo get_class($caught_error), ': ', $caught_error->getMessage(), "\n";
    }
}

echo "comparisons and jumps:\n";
$loop_count = 0;
do {
    $loop_count++;
} while ($loop_count < 5 || $loop_count === 5);
var_dump($loop_count);
for ($index_a = 0, $index_b = 10; $index_a <= $index_b && $index_a != 4; $index_a++, $index_b--) {
}
var_dump($index_a, $index_b, $index_a <=> $index_b, $index_b <=> $index_a, 3 <=> 3);
$kept_result = $index_a < $index_b;
if ($kept_result) {
    echo "kept true\n";
}
var_dump($kept_result, $index_a == 4, $index_a !== 4, 5 & 3, 5 | 3, 5 ^ 3);
$null_value = null;
$zero_number = 0;
while ($null_value) {
    echo "never\n";
}
if ($zero_number) {
    echo "never\n";
} elseif (!$zero_number) {
    echo "zero is false\n";
}

echo "assignments:\n";
$first_value = $second_value = 5;
$third_value = $first_value;
$third_value += $second_value;
$chained_value = ($first_value += 2) * 3;
$step_result = $first_value++ + ++$first_value;
var_dump($first_value, $second_value, $third_value, $chained_value, $step_result);
$float_value = 1.5;
$float_value = $float_value + 2 * 0.25;
$mixed_value = 3 - 0.5;
$bool_value = true;
$copy_value = $bool_value;
$copy_value = null;
var_dump($float_value, $mixed_value, 0.1 + 0.2, 1e308 * 10, 2 * 1.5, $bool_value, $copy_value);

echo "references:\n";
$counted_number = 0;
$counted_alias = &$counted_number;
for ($index_a = 0; $index_a < 3; $index_a++) {
    $counted_alias += $index_a;
    $counted_number++;
}
var_dump($counted_number, $counted_alias);
$loop_index = 0;
$index_alias = &$loop_index;
for (; $loop_index < 3; $loop_index++) {
    $index_alias = $index_alias + 1;
}
var_dump($loop_index);
$plain_number = 1;
$number_alias = &$plain_number;
$plain_number = 7;
var_dump($number_alias);

echo "other types fall back:\n";
$text_number = '5';
$text_number++;
$text_sum = '10' + 5;
$text_letter = 'a';
$text_letter++;
$array_sum = [1] + [1, 2];
var_dump($text_number, $text_sum, $text_letter, $array_sum, '5' == 5, 5 < '10', null + 1, true + 1);
$unset_total += 3;
var_dump($unset_total);
$unset_step++;
var_dump($unset_step);
var_dump($never_set < 1);

echo "destructors keep their moment:\n";
final class NoisyValue
{
    public function __construct(public int $value_number)
    {
    }

    public function __destruct()
    {
        echo "  destruct {$this->value_number}\n";
    }
}
$held_value = new NoisyValue(1);
for ($index_a = 0; $index_a < 2; $index_a++) {
    echo "  before {$index_a}\n";
    $held_value = $index_a;
    echo "  after {$index_a}\n";
    $held_value = new NoisyValue($index_a + 2);
}
$held_value = 0;
echo "  loop done\n";
$text_value = str_repeat('x', 3);
$text_value = 4;
$text_value += 1;
var_dump($text_value);

echo "included file with shared variables:\n";
$shared_total = 1;
$included_result = include __DIR__ . '/fast_loop_included.php';
var_dump($shared_total, $shared_index, $shared_flag, $included_result);

function sum_to_limit(int $limit_number): int|float
{
    $total_number = 0;
    for ($index_number = 1; $index_number <= $limit_number; $index_number++) {
        if ($index_number % 3 == 0) {
            continue;
        }
        $total_number += $index_number;
    }
    return $total_number;
}

echo "inside a function:\n";
var_dump(sum_to_limit(10), sum_to_limit(0), sum_to_limit(1000));
