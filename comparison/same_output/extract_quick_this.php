<?php
// `extract` in one step, the same call on arrays with the same keys, then
// on one whose key is `this`: PHP's error, with the variables before it
// written.
function take_plain($given_items)
{
    $first_number = 5;
    $taken_count = extract($given_items);
    echo $first_number, ' ', $second_number ?? 'none', ' ', $taken_count, ' ', count(get_defined_vars()), "\n";
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    take_plain(['first_number' => $turn_index, 'second_number' => $turn_index * 2]);
}
take_plain(['first_number' => 7, 'this' => 19, 'second_number' => 20]);
