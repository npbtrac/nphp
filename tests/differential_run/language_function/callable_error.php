<?php
class Plain {}
foreach (['strtoupper_missing', [1, 2, 3], ['Plain'], 42, new Plain] as $index => $callable) {
    echo $index, "\n";
}
function try_call($callable) { return $callable(); }
try_call([new Plain, 'missing']);
