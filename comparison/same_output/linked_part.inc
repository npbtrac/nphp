<?php
global $counted;
static $times = 0;
$times++;
$counted .= $times;
foreach ($rows as &$row) {
    $row .= '.';
}
$last = &$rows[count($rows) - 1];
echo $row, $last, $times, "\n";
