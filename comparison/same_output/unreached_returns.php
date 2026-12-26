<?php
// A function whose last step is a `return` that is not reached: a jump
// goes past it, and what the function gives is `null`.
function show_value($value)
{
    if ($value === [7]) {
        show_value($value[0]);
    }
    echo $value === null ? 'null' : $value, ' ';
}
function pick_never($number)
{
    if (5 === 1) {
        return (int) $number % 10 + 1;
    }
}
function pick_text($number)
{
    if (false) {
        return 'text ' . $number * 2;
    }
}
function pick_some($number)
{
    if ($number === 2) {
        return (int) $number % 10 + 1;
    }
}
function pick_late($number)
{
    while ($number < 5) {
        $number++;
        if ($number === 4) {
            break;
        }
    }
    if (0) {
        return $number + $number;
    }
}
$number = rand(1, 1);
for ($turn = 0; $turn < 3; $turn++) {
    show_value(pick_never($number));
    show_value(pick_text($number));
    show_value(pick_some($number + $turn));
    show_value(pick_late($turn));
}
echo "\n";
$picked = 'before';
$picked = pick_never($number);
echo $picked, $picked ?? 'nothing', "\n";
$picked_items = [pick_never($number), pick_text($number), 'last' => pick_late($number)];
foreach ($picked_items as $picked_key => $picked_item) {
    echo $picked_key, '=';
    show_value($picked_item);
}
echo pick_never($number) . pick_late($number), "\n";
