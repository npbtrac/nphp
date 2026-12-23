<?php
// The other of the two files conditional_defaults.php picks from.
function take_file_part($wide = BASE_SIZE, $deep = [__LINE__], $tall = 'two') {
    return "2:$wide,$deep[0],$tall," . func_num_args();
}
if (!function_exists('take_inner_part')) {
    function take_inner_part($width = 'w', $depth = __FUNCTION__) { return "$width$depth"; }
} else {
    function take_inner_part() { return 'never'; }
}
echo take_inner_part(depth: 'inside'), ' ', take_file_part(deep: [9]), "\n";
