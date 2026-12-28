<?php
if ($left == 0) return 100;
$left--;
return count_down($left) + $left % 3;
