--TEST--
--CLEAN-- removes what the test leaves
--FILE--
<?php
file_put_contents(__DIR__ . "/clean_after_left.txt", "x");
echo "written";
--CLEAN--
<?php
unlink(__DIR__ . "/clean_after_left.txt");
--EXPECT--
written
