<?php
// Returning by reference from a void function is deprecated.
echo "start\n";
if (true) {
    function &inner_void(int $a = null,
        $c): void {
        return;
    }
}
$r = &inner_void(1, 2);
var_dump($r);
$f = function &(int $k = null): void { };
$f();
function
 &late_void(
): 
void {}
eval('function &from_eval(): void {} from_eval(); $k = function &(): void {}; $k();');
function &never_back(): never { exit("bye\n"); }
never_back();
