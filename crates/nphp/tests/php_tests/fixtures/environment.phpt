--TEST--
--ENV-- gives the environment
--ENV--
NPHP_FIXTURE_VALUE=seven
--FILE--
<?php
echo getenv("NPHP_FIXTURE_VALUE");
--EXPECT--
seven
