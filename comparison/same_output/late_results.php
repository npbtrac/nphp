<?php

// A step that warns gives its result after the warning's handler has run,
// as PHP does: the handler finds the variable as it was, and what it
// writes there itself is written over. Each kind of step that warns, in
// turns. No line here reads the variable through a reference, `global` or
// `eval`: nphp then works the results out in another way, which
// `late_shared_results.php` checks.

function show_value($shown_value)
{
    if ($shown_value === null) {
        return "null";
    }
    if ($shown_value === true || $shown_value === false) {
        return $shown_value ? "true" : "false";
    }
    if ((array) $shown_value === $shown_value) {
        $shown_text = "[";
        foreach ($shown_value as $item_key => $item_value) {
            $shown_text .= $item_key . "=>" . show_value($item_value) . ",";
        }
        return $shown_text . "]";
    }
    return "" . $shown_value;
}

function take_warning($warning_level, $warning_text)
{
    echo "<", $warning_text, " was ", show_value($GLOBALS["kept"] ?? null), ">\n";
    $GLOBALS["kept"] = 7;
    return true;
}

function show_kept($step_name)
{
    echo $step_name, ": ", show_value($GLOBALS["kept"] ?? null), "\n";
}

set_error_handler("take_warning");
$mixed_text = "5x";
$short_list = [1];
$huge_number = 1e300 * 1e300;
$half_number = 1.5;
$no_value = null;
$plain_text = "abc";
$far_place = 9;

// The variable that takes the result, in turns, so that what an earlier
// turn left is there.
for ($turn_number = 0; $turn_number < 3; $turn_number++) {
    $kept = "old";
    $kept = $mixed_text + 1;
    show_kept("sum");
    $kept = $mixed_text * $mixed_text;
    show_kept("product");
    $kept = "ab" . $short_list;
    show_kept("join");
    $kept = $plain_text . $short_list . $turn_number . "z";
    show_kept("long join");
    $kept = "<$short_list[0] $short_list>";
    show_kept("text");
    $kept = (int) $huge_number;
    show_kept("int cast");
    $kept = (string) $short_list;
    show_kept("string cast");
    $kept = 1.5 % 2;
    show_kept("remainder");
    $kept = $half_number | 4;
    show_kept("bits");
    $kept = $short_list[5];
    show_kept("missing key");
    $kept = $short_list["name"];
    show_kept("missing name");
    $kept = $short_list[$half_number];
    show_kept("fraction key");
    $kept = $plain_text[$far_place];
    show_kept("missing byte");
    $kept = $plain_text[$half_number];
    show_kept("fraction byte");
    $kept = $no_value[0];
    show_kept("key of null");
    $kept = $short_list["name"]["other"];
    show_kept("missing path");
    $kept = $unknown_name;
    show_kept("no value");
    $kept = $unknown_name + 2;
    show_kept("sum with no value");
    $kept = [$half_number => 1, 2];
    show_kept("fraction in array");
    $kept = [null => 1];
    show_kept("null in array");
    $kept = [$unknown_name];
    show_kept("no value in array");
    $kept = [$turn_number, $short_list[4]];
    show_kept("missing key in array");
    $other_items = [1, 2, 3];
    $kept = $other_items[$half_number] = 3;
    show_kept("written element");
    $kept = $other_items[8]++;
    show_kept("missing element stepped");
    $kept = $other_items[9] .= "q";
    show_kept("missing element joined");
}

// The variable is read by the step too.
for ($turn_number = 0; $turn_number < 3; $turn_number++) {
    $kept = 4;
    $kept += $mixed_text;
    show_kept("added");
    $kept = "4x";
    $kept -= 1;
    show_kept("taken off");
    $kept = "start";
    $kept .= $short_list;
    show_kept("joined to");
    $kept = [1, 2];
    $kept = (string) $kept;
    show_kept("own cast");
    $kept = [1, 2];
    $kept = $kept[5];
    show_kept("own missing key");
    $kept = $huge_number;
    $kept = (int) $kept;
    show_kept("own int cast");
}

// `++` and `--`.
foreach ([true, false, null, "", "ab", "a-", "5x"] as $start_value) {
    $kept = $start_value;
    $kept--;
    show_kept("after --");
    $kept = $start_value;
    $kept++;
    show_kept("after ++");
    $kept = $start_value;
    --$kept;
    show_kept("before --");
    $kept = $start_value;
    ++$kept;
    show_kept("before ++");
    $kept = $start_value;
    $old_value = $kept--;
    echo show_value($old_value), " then ";
    show_kept("old and new");
    $kept = $start_value;
    $new_value = ++$kept;
    echo show_value($new_value), " and ";
    show_kept("new and new");
    $stepped_value = $start_value;
    $kept = "old";
    $kept = $stepped_value--;
    show_kept("old value");
    $kept = $start_value;
    $kept = $kept++;
    show_kept("own old value");
}

// Values functions convert and give.
function give_whole(int $whole_number)
{
    return $whole_number;
}

function give_missing($list_value)
{
    return $list_value[3];
}

$kept = "old";
$kept = give_whole(2.5);
show_kept("converted argument");
$kept = give_missing($short_list);
show_kept("given result");

// Nested, and stored twice.
$kept = "old";
$copied_value = $kept = $short_list[5];
show_kept("stored twice " . show_value($copied_value));
$kept = ($mixed_text + 1) . $short_list;
show_kept("two warnings");
$kept = $turn_number > 1 ? "a" . $short_list : 2;
show_kept("chosen");

// A handler that leaves the message to PHP, and one that unsets the
// variable.
function leave_message()
{
    $GLOBALS["kept"] = "left";
    return false;
}
set_error_handler("leave_message");
$kept = "ab" . $short_list;
show_kept("left join");
$kept = @$short_list[5];
show_kept("quiet missing key");
restore_error_handler();
function unset_variable()
{
    unset($GLOBALS["kept"]);
    return true;
}
set_error_handler("unset_variable");
for ($turn_number = 0; $turn_number < 2; $turn_number++) {
    $kept = "ab" . $short_list;
    show_kept("unset join");
    $kept = $short_list[5];
    show_kept("unset missing key");
}
restore_error_handler();

// A handler that ends the script: nothing is stored after it.
function end_script()
{
    echo "ends with ", show_value($GLOBALS["kept"]), "\n";
    $GLOBALS["kept"] = "last";
    exit(0);
}
register_shutdown_function("show_kept", "at the end");
set_error_handler("end_script");
$kept = "old";
$kept = "ab" . $short_list;
show_kept("never here");
