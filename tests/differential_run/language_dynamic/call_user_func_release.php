<?php
class D { function __destruct() { echo "dtor\n"; } }
try { call_user_func(new D); } catch (Error $e) { echo "caught\n"; echo $e->getTraceAsString(), "\n"; }
echo "after\n";
