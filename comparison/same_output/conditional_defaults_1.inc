<?php
// One of the two files conditional_defaults.php picks from.
function take_file_part($tall = 'one', $wide = 1) { return "1:$tall,$wide"; }
if (true) {
    function take_inner_part($depth, $width) { return 'one'; }
}
