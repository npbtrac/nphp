--TEST--
A test PHP skips
--SKIPIF--
<?php echo "skip always skipped";
--FILE--
<?php
echo "never run";
--EXPECT--
never run
