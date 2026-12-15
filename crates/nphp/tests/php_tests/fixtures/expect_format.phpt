--TEST--
--EXPECTF-- with the words PHP runner knows, and a --SKIPIF-- that lets it run
--SKIPIF--
<?php
if (PHP_VERSION_ID < 80500) {
    die("skip needs PHP 8.5");
}
--FILE--
<?php
echo 1.5, " ", __FILE__, " ", __LINE__, "\n";
echo "end";
--EXPECTF--
%f %sexpect_format.php %d
%s
