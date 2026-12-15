--TEST--
--FILEEOF-- has no line end at its end
--FILEEOF--
<?php
echo "no line end";
?>

--EXPECT--
no line end
