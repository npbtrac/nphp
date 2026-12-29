<?php
// Values whose types nphp knows from what was written last (epic 20,
// story 2): a cast that could only warn is left out for them, so each way
// to change the value between has to be seen.
function change_global() { global $first_value; $first_value = [1]; return 'called'; }
function change_through(&$changed_value) { $changed_value = 2.5; return 7; }
function list_locals($given_value) {
    $local_text = 'local' . $given_value;
    $local_number = strlen_of($local_text);
    foreach ([1, 2] as $loop_number) {
        echo sprintf('%s %d %s', $local_text, $local_number, $loop_number), "\n";
        $local_text = $loop_number === 1 ? null : 'again';
        $local_number = 1.9;
    }
    static $kept_number = 0;
    $kept_number++;
    echo sprintf('%d %s', $kept_number, $kept_number), "\n";
    $GLOBALS['first_value'] = false;
    return sprintf('%s', $local_text);
}
function strlen_of($given_text) { return intval(rand(3, 3)); }

$first_value = 'text' . rand(1, 1);
$whole_number = rand(5, 5);
echo sprintf('%s: %d', $first_value, $whole_number), "\n";
// Changed by a later value of the same call.
echo sprintf('%s %s %s', $first_value, $first_value = 'new', $first_value), "\n";
echo sprintf('%s %d %s', $whole_number, $whole_number++, ++$whole_number), "\n";
echo sprintf('%s %s', $first_value, change_global()), "\n";
echo sprintf('%s', $first_value), "\n";
$first_value = 'text';
echo sprintf('%s %s %d', $whole_number, change_through($whole_number), $whole_number), "\n";
// Through a reference, and through a name.
$whole_number = 5;
$other_name = &$whole_number;
$other_name = 'a reference';
echo sprintf('%s %d', $whole_number, $whole_number), "\n";
unset($other_name);
$whole_number = 5;
$variable_name = 'whole_number';
$$variable_name = null;
echo sprintf('<%s> %d', $whole_number, $whole_number), "\n";
foreach ([1.5, 'x', null, 3] as $whole_number) { echo sprintf('<%s> %d', $whole_number, $whole_number), "\n"; }
foreach (['whole_number' => 1.25] as $changed_name => $changed_value) { $$changed_name = $changed_value; }
echo sprintf('<%s> %d', $whole_number, $whole_number), "\n";
extract(['whole_number' => 'extracted']);
echo sprintf('<%s> %d', $whole_number, $whole_number), "\n";
// Written on one way only, and overflown.
$whole_number = 1;
if (rand(1, 1) === 1) { $whole_number = [2]; }
echo sprintf('%s %d', $whole_number, $whole_number), "\n";
$whole_number = PHP_INT_MAX;
$whole_number++;
echo sprintf('%s %d', $whole_number, 1), "\n";
for ($loop_index = 0; $loop_index < 3; $loop_index++) {
    if ($loop_index > 0) { echo sprintf('%s-%d', $loop_text, $loop_index), "\n"; }
    $loop_text = 'turn' . $loop_index;
    if ($loop_index === 1) { unset($loop_text); }
}
echo list_locals(rand(4, 4)), "\n";
var_dump($first_value);
// A function that handles errors changes the values between the warnings.
$first_value = 'before';
$whole_number = 8;
set_error_handler(function ($error_level, $error_message) {
    echo "handled $error_message\n";
    $GLOBALS['first_value'] = 'changed';
    $GLOBALS['whole_number'] = 2.75;
    return true;
});
echo sprintf('%s %d %s', $first_value, $missing_value, $whole_number), "\n";
$first_value = 'before';
$whole_number = 8;
echo $missing_value, sprintf('%s %d', $first_value, $whole_number), "\n";
eval('$first_value = 9.5; $whole_number = "from eval";');
echo sprintf('%s %d', $first_value, $whole_number), "\n";

// A function changes the variables of code that calls it from `eval`.
function change_count($new_value)
{
    $GLOBALS['item_count'] = $new_value;
}
eval('$item_count = 5; change_count([1]); echo sprintf("%s has %d", "list", $item_count), "\n";');
eval('$item_count = 5; change_count("7 items"); echo sprintf("%s has %d", "text", $item_count), "\n";');
eval('$item_count = 5; echo sprintf("%s has %d", "none", $item_count), "\n";');
