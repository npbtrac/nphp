--TEST--
--INI-- gives settings
--INI--
display_errors=0
--FILE--
<?php
echo $missing_value;
echo "after";
--EXPECT--
after
