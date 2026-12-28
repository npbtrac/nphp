<?php
// what a pipe gives, handed to a parameter by reference
function bump(&$number) { $number++; return $number; }
function add_three($number) { return $number + 3; }
function &counted($step) { static $total = 0; $total += $step; return $total; }
function join_both(&$first, $second, &$third) { $first .= $second; $third .= '!'; return $first . $third; }
$plus = fn($number) => $number + 1;
$raise = function (&$number) { $number *= 2; return $number; };
echo bump(4 |> add_three(...)), "\n";
echo bump(4 |> $plus), "\n";
echo $raise(4 |> $plus), "\n";
echo $raise((4 |> $plus)), "\n";
echo bump(5 |> counted(...)), ' ', counted(0), "\n";
echo $raise(1 |> counted(...)), ' ', counted(0), "\n";
echo join_both('a' |> (fn($text) => $text . 'b'), 1 |> $plus, 2 |> $plus), "\n";
echo bump([4, 5] |> count(...)), "\n";
echo $raise([4, 5] |> count(...)), "\n";
$name = 'bump';
echo $name(7 |> $plus), ' ', call_user_func('add_three', 7 |> $plus), "\n";
echo bump(number: 7 |> $plus), "\n";
echo bump(...[1 |> $plus]), "\n";
$list = [$raise, 'bump'];
foreach ($list as $value) {
    echo $value(9 |> $plus |> add_three(...)), "\n";
}
echo (8 |> $plus) |> $plus, "\n";
