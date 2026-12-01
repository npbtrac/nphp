<?php
class Tracked {
    public $label;
    public function __construct($label) { $this->label = $label; echo "make $label\n"; }
    public function __destruct() { echo "destroy {$this->label}\n"; }
}
function makeLocal() { $local = new Tracked('local'); echo "in function\n"; }
makeLocal();
$first = new Tracked('first');
$first = null;
new Tracked('statement');
$kept = new Tracked('kept');
$shared = new Tracked('shared');
$alias = $shared;
$list = [new Tracked('in array')];
class Holder { public static $held; }
Holder::$held = new Tracked('static');
echo "end\n";
