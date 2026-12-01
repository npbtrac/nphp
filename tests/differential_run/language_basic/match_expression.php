<?php
function classify($value) {
    return match (true) {
        $value < 0 => 'negative',
        $value === 0, $value === 0.0 => 'zero',
        $value < 10 => 'small',
        default => 'large',
    };
}
foreach ([-5, 0, 0.0, 7, 100] as $number) {
    echo $number, ': ', classify($number), "\n";
}
$code = '2';
echo match ($code) { 2 => 'int two', '2' => 'string two' }, "\n";
echo match (3) { 1, 2 => 'low', default => 'other', 3 => 'three' }, "\n";
$calls = 0;
function counted($value) { global $calls; $calls++; return $value; }
echo match (2) { counted(1) => 'one', counted(2) => 'two', counted(3) => 'three' }, "\n";
var_dump($calls);
echo match ('missing') { 'a' => 1 };
