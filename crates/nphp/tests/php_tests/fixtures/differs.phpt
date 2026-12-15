--TEST--
A test nphp prints differently: its memory is its own
--FILE--
<?php
if (memory_get_usage() > 200000) {
    echo "big";
} else {
    echo "small";
}
--EXPECT--
big
