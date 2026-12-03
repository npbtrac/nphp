<?php
// Included by fast_loop_edge.php: it shares the includer's variables.
for ($shared_index = 0; $shared_index < 3; $shared_index++) {
    $shared_total += $shared_index * 2;
}
$shared_flag = $shared_total > 5;
return $shared_total % 4;
