<?php
// Where the steps of a loop lead: out of it, over its last step, from an
// inner loop past the outer one's end, and in functions with more
// variables than a step of the loop of numbers has room for (improvement
// of epic 18: a step holds its slots and its jumps as the processor
// addresses them).
function leave_loops($limit) {
  $sum = 0; $j = -1;
  for ($i = 0; $i < 50; $i++) {
    if ($i === $limit) { break; }
    for ($j = 0; $j < 6; $j++) {
      if ($j === 4 && $i === $limit - 3) { continue 2; }
      if ($i * $j > 70) { break 2; }
      if ($j > $i) { continue; }
      $sum += $i * $j;
      if ($sum % 7 === 0) { $sum++; } else { $sum += 2; }
    }
    if ($i % 5 === 0) { $sum -= $i; }
  }
  return $i . '/' . $j . '/' . $sum;
}
foreach ([0, 1, 3, 4, 9, 40, 60] as $limit) { echo $limit, ': ', leave_loops($limit), "\n"; }

function return_from_loops($items, $wanted) {
  foreach ($items as $key => $item) {
    $turns = 0;
    while (true) {
      if ($item === $wanted) { return $key . ' after ' . $turns; }
      if (++$turns > $item) { break; }
    }
  }
  return 'none after ' . $turns;
}
echo return_from_loops([4, 8, 2, 9], 2), "\n", return_from_loops([4, 8, 2, 9], 5), "\n";
do { $once = ($once ?? 0) + 1; } while ($once < 3);
echo $once, "\n";
for ($i = 0; ; ) { if ($i++ > 5) { if ($i > 8) { break; } } }
echo $i, "\n";

// The first and the last of many variables, on both sides of the number of
// slots a step has room for.
foreach ([32700, 32764, 32765, 32766, 32767, 32768, 32769, 33000] as $variable_count) {
  $function_name = 'add_many_' . $variable_count;
  $variable_text = '';
  for ($i = 0; $i < $variable_count - 4; $i++) { $variable_text .= '$v' . $i . '=' . ($i & 7) . ';'; }
  $last_name = '$v' . ($variable_count - 5);
  eval('function ' . $function_name . '($turns) {' . $variable_text . '
    $items = [3, 1, 2]; $sum = 0;
    for ($i = 0; $i < $turns; $i++) {
      ' . $last_name . ' += $i; $v0 += ' . $last_name . '; $v1 = $items[$i % 3] + $v0;
      if ($v1 > 60) { ' . $last_name . ' = 1; $v0 = 0; }
      foreach ($items as $key => $item) { $sum += $key * $item + $v1; }
    }
    return $v0 . " " . $v1 . " " . ' . $last_name . ' . " " . $sum;
  }');
  echo $variable_count, ': ', $function_name(40), "\n";
}
