<?php
// a reference that comes through a pipe
function &counted($step) { static $total = 0; $total += $step; return $total; }
function &by_pipe($step) { return $step |> counted(...); }
function &by_two($step) { return $step |> (fn($s) => $s + 1) |> counted(...); }
$kept = &by_pipe(2); $kept += 10; echo counted(1), ' ', $kept, "\n";
$other = &by_two(3); $other = 100; echo counted(1), ' ', $kept, "\n";
$plain = 5 |> counted(...); $plain = 0; echo counted(0), "\n";
function add_one(&$number) { $number++; return $number; }
echo add_one(by_pipe(1)), ' ', counted(0), "\n";
$pick = fn&($step) => $step |> counted(...);
$last = &$pick(4); $last = 7; echo counted(0), "\n";
