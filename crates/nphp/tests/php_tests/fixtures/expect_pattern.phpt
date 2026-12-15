--TEST--
--EXPECTREGEX--
--FILE--
<?php
echo "abc", 123;
--EXPECTREGEX--
abc\d+
