<?php
// Where a copied call of a value warns or stops (epic 19, story 5): the
// stack trace shows the closure's call and the one it was copied in.
function apply_twice($f, $x) { return $f($f($x)); }
function make_adder($n) { return function ($x) use ($n) { return $x + $n; }; }
$add = make_adder(3);
$text = fn($v) => $v . '!';
$list = [make_adder(1), make_adder(2), make_adder(4)];
echo apply_twice($add, 1), apply_twice($text, 2), apply_twice($add, 7), "\n";
for ($i = 0; $i < 6; $i++) {
    echo $list[$i % 3]($i), ' ';
}
echo "\n", apply_twice($add, '4 kg'), "\n";
set_error_handler(function ($level, $message, $file, $line) {
    echo "<$message $line>";
    return true;
});
echo apply_twice($add, '4 kg'), "\n";
$other = function (int $q) { return $q % 0; };
function apply_outside($g) { return apply_twice($g, 5); }
echo apply_outside($add), "\n";
echo apply_outside($other), "\n";
