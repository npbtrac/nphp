<?php
// One of the five files a turn of every_feature.php may include: a sum made by a loop.
$step_total = 0;
for ($step_number = $included_number % 4; $step_number >= 0; $step_number--) {
    $step_total += $step_number;
}
return $step_total;
