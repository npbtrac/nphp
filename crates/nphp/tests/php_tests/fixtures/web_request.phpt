--TEST--
--GET-- needs a web request
--GET--
name=value
--FILE--
<?php
echo $_GET["name"];
--EXPECT--
value
