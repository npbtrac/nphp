--TEST--
A test with a function nphp does not have yet
--FILE--
<?php
echo serialize('abc');
--EXPECT--
s:3:"abc";
