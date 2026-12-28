<?php
// Values that others hold too, written over in a loop: a string or an
// array is let go by one of its holders, by its last one, and by the one
// that is given it again (improvement of epic 18: letting go is one piece
// of code compiled programs share).
function overwrite_values($turns) {
  $kept_text = ''; $kept_list = []; $sum = 0;
  for ($i = 0; $i < $turns; $i++) {
    $text = 'text ' . ($i % 4);
    $list = [$i, $text, [$i % 3]];
    $other_text = $text; $other_list = $list;
    if ($i % 3 === 0) { $kept_text = $text; $kept_list = $list; }
    $text = $i; $list = $text;
    $other_text .= '!'; $other_list[] = $other_text;
    $other_list[2][0]++;
    $sum += ($other_text === 'text 1!' ? 7 : 1) + count($other_list) + $other_list[2][0] + $kept_list[2][0] + $list;
    $other_text = null; $other_list = $other_list[2];
    $kept_text = $kept_text; $kept_list = $kept_list;
    if ($i % 5 === 4) { $kept_list = $other_list + [2 => [$i], 3 => $kept_text]; }
  }
  return $sum . ' ' . $kept_text . ' ' . json_view($kept_list);
}
function json_view($value) {
  if ((array) $value !== $value) { return $value; }
  $parts = '';
  foreach ($value as $key => $item) { $parts .= $key . '=>' . json_view($item) . ','; }
  return '[' . $parts . ']';
}
foreach ([1, 4, 5, 6, 100] as $turns) { echo overwrite_values($turns), "\n"; }

// Calls of the script's functions from an error handler and from eval,
// with different numbers of values held at the call.
function halve_number($number) { return $number / 2 + 0.25; }
function join_five($a, $b, $c, $d, $e) { return $a . $b . $c . $d . halve_number($e); }
function handle_warning($level, $message) {
  static $calls = 0; $calls++;
  echo $calls, ' ', $message, ' ', join_five(1, 'b', 3.5, 'd', $calls), "\n";
  return true;
}
set_error_handler('handle_warning');
for ($i = 0; $i < 3; $i++) {
  echo 1 + halve_number($i + $missing), "\n";
  echo join_five($i, $missing, halve_number($i), 'x' . $missing_too, 4), "\n";
  echo $i . eval('return halve_number($i) . join_five($i, 2, $nothing, 4, halve_number(5));') . $i, "\n";
}
