<?php
// str_repeat() past memory_limit: PHP's fatal error, then the shutdown
// functions run (and can allocate again), but no destructor does, and the
// output buffers are discarded.
require __DIR__ . '/shutdown_report.inc';
ini_set('memory_limit', '8M');
register_shutdown_function(function () {
    echo "a shutdown function can allocate again: ", strlen(str_repeat('x', 1024 * 1024)), "\n";
});
class Witness {
    public function __destruct() { echo "no destructor runs after the fatal error\n"; }
}
$witness = new Witness();
echo "before\n";
ob_start();
echo "discarded\n";
$big_text = str_repeat('a', 16 * 1024 * 1024);
echo "not reached\n";
