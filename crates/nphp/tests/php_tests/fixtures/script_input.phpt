--TEST--
--STDIN-- gives the script its input
--STDIN--
typed line
--FILE--
<?php
echo fgets(STDIN);
--EXPECT--
typed line
