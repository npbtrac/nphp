<?php
// Which values count as true, ++ and -- on every number, and the results of !, && and ||.
$v = null; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (null) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = true; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (true) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = false; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (false) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = 0; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (0) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = 1; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (1) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = -1; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (-1) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = 0.0; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (0.0) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = -0.0; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (-0.0) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = 0.5; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (0.5) { echo 'T'; } else { echo 'F'; } echo "\n";
$v = ''; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if ('') { echo 'T'; } else { echo 'F'; } echo "\n";
$v = '0'; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if ('0') { echo 'T'; } else { echo 'F'; } echo "\n";
$v = '0.0'; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if ('0.0') { echo 'T'; } else { echo 'F'; } echo "\n";
$v = ' '; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if (' ') { echo 'T'; } else { echo 'F'; } echo "\n";
$v = 'a'; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if ('a') { echo 'T'; } else { echo 'F'; } echo "\n";
$v = '00'; if ($v) { echo 'T'; } else { echo 'F'; } echo !$v, ' '; if ('00') { echo 'T'; } else { echo 'F'; } echo "\n";
$i = 0.5; $i++; echo $i, ' '; $i--; $i--; echo $i, "\n";
$b = 9223372036854775807; $b++; echo $b, ' '; $c = -9223372036854775807 - 1; $c--; echo $c, "\n";
echo 1 && 0, '|', 1 || 0, '|', !1, '|', !0, '|', 0 || 'a', '|', null && $never, '|', 1 || $never, "\n";
