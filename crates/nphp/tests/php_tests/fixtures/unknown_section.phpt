--TEST--
PHP runner refuses a section it does not know
--NOT_A_SECTION--
--FILE--
<?php
echo 1;
--EXPECT--
1
