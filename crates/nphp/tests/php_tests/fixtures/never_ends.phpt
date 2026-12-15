--TEST--
A test that never ends
--FILE--
<?php
while (true) {
}
--EXPECT--
never printed
