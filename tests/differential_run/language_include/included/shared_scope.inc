<?php
// Runs with the includer's variables.
$created_value = "created by the included file";
echo "included sees: ", $includer_value, "\n";
return $includer_value . "!";
