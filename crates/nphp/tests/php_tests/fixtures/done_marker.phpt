--TEST--
A --FILE-- ends at ===DONE===
--FILE--
<?php
echo "before";
?>
===DONE===
this line is not part of the script
--EXPECT--
before===DONE===
