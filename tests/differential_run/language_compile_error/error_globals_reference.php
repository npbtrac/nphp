<?php
// A reference to $GLOBALS itself is a compile error (PHP 8.1+).
echo "never printed\n";
$globalsAlias = &$GLOBALS;
