<?php
$set_value = 1;
$null_value = null;
var_dump(isset($set_value), isset($null_value), isset($missing_value), isset($set_value, $missing_value));
var_dump(empty($set_value), empty($null_value), empty($missing_value), empty("0"), empty(0.0));
unset($set_value);
var_dump(isset($set_value));
echo $set_value;
echo @$silenced_value, "silenced\n";
var_dump((int) "1e3", (float) "1.5abc", (string) 1.5, (bool) "0", (bool) "0.0", (int) 1e20);
