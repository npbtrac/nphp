<?php
// $GLOBALS itself can't be written (PHP 8.1+), only its elements.
echo "never printed\n";
function resetGlobals() {
    $GLOBALS = [];
}
