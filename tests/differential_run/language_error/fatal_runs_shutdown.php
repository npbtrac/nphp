<?php
class D { function __destruct() { echo "no destructor after a fatal error\n"; } }
$d = new D;
register_shutdown_function(function () { echo "shutdown runs after a fatal error\n"; });
ob_start();
echo "buffered before the error\n";
function deep() { trigger_error("stop here", E_USER_ERROR); }
deep();
