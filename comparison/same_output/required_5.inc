<?php
// One of the five files a turn of every_feature.php may require: a sum made by a loop.
function work_required_5($given_number) {
    $step_total = 1;
    do {
        $step_total += $given_number % 5;
        $given_number = (int) ($given_number / 10);
    } while ($given_number > 0);
    return $step_total;
}
