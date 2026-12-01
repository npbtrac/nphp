<?php

// Code before __halt_compiler() runs; everything after it is raw data,
// readable through __COMPILER_HALT_OFFSET__. Composer's .phar uses this.
$data = file_get_contents(__FILE__, offset: __COMPILER_HALT_OFFSET__);
echo trim($data), "\n";

__halt_compiler();
<?php this is not code: $x = 'unterminated "string
/* not a comment
