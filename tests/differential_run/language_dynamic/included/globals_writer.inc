<?php
$GLOBALS['fromInclude'] = 'included';
function readIncluded() {
    return $GLOBALS['fromInclude'] . '!';
}
