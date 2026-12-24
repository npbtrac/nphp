<?php
// Read by default_values.php, by a worked-out path.
if (!isset($include_count)) {
    $include_count = 0;
}
$include_count++;
echo 'included ', $include_count, ' ', join_three(third: $include_count), "\n";
