<?php
// A value of a call, given to a call whose own value its type refuses: the
// stack trace shows it as it was given.
declare(strict_types=1);
function join_mark($given_value) { return $given_value . '!'; }
function count_mark($given_value): int { return $given_value . '?'; }
$turn_count = rand(3, 3);
for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
    echo $turn_index, ' ', join_mark(join_mark($turn_index)), ' ';
    if ($turn_index === 2) { echo count_mark(join_mark($turn_index)); }
}
