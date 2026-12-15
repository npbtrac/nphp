--TEST--
--ARGS-- gives the script arguments
--ARGS--
one two
--FILE--
<?php
echo $argv[1], $argv[2];
--EXPECT--
onetwo
