<?php
// A variable found by its name (`$$name`, `${...}`), epic 15, story 2.

// The ticket's script.
$field_name = 'unit_price';
$$field_name = 4;
echo $unit_price, ' ', ${'unit' . '_price'} + 1, "\n";

// Names from a joined string, a number, a float, true and null.
${'joined' . '_' . 'name'} = 'joined';
${7} = 'seven';
${2.5} = 'two and a half';
${true} = 'true is "1"';
${null} = 'null is ""';
echo $joined_name, ' | ', ${'7'}, ' | ', ${'2.5'}, ' | ', ${1}, ' | ', ${false}, "\n";

// A name that is not a usual name.
${'unit price'} = 12;
${'line' . "\n" . 'break'} = 'two lines';
echo ${'unit price'} * 2, ' ', ${"line\nbreak"}, "\n";

// Made by name and read by its plain name, and the other way round.
$plain_name = 'plain';
$variable_label = 'plain_name';
echo $$variable_label, "\n";
$$variable_label = 'changed by name';
echo $plain_name, "\n";
$made_name = 'made_by_name';
$$made_name = 3;
$made_by_name = $made_by_name + 1;
echo ${'made_by' . '_name'}, "\n";

// Inside a loop.
for ($loop_index = 0; $loop_index < 5; $loop_index++) {
    ${'row_' . $loop_index} = $loop_index * $loop_index;
}
$row_total = 0;
for ($loop_index = 0; $loop_index < 5; $loop_index++) {
    $row_total = $row_total + ${'row_' . $loop_index};
}
echo $row_total, ' ', $row_4, "\n";

// Inside a function: its own variables; the same name outside stays.
$shared_name = 'outside';
function change_by_name($variable_name) {
    $$variable_name = 'inside';
    ${'only_' . $variable_name} = 1;
    return $$variable_name . ' ' . ${'only_' . $variable_name};
}
echo change_by_name('shared_name'), ' ', $shared_name, "\n";
echo change_by_name('other_name'), ' ', $shared_name, "\n";

// Names that are names: `$$$name`; a name is read when the value is
// written, so `$$picked_name` here is `$other_value`.
$first_link = 'second_link';
$second_link = 'third_link';
$third_link = 'end';
echo $$$first_link, "\n";
$picked_name = 'picked_value';
$$picked_name = ($picked_name = 'other_value');
echo $other_value, ' ', $picked_name, "\n";

// A function that calls itself, each call with its own variables.
function count_down($depth_left) {
    ${'level_' . $depth_left} = $depth_left;
    if ($depth_left == 0) {
        return 0;
    }
    return count_down($depth_left - 1) + ${'level_' . $depth_left};
}
echo count_down(100), "\n";
