<?php
// Constants made while the script runs (`define`, `defined`, `constant`,
// and a constant read by its name), epic 15, story 4.

// The ticket's script.
$constant_name = 'TAX_' . 'PERCENT';
define($constant_name, 8);
echo TAX_PERCENT, ' ', constant($constant_name) + 1, "\n";

// Every type of value.
define('WHOLE_VALUE', 7);
define('FLOAT_VALUE', 2.5);
define('TEXT_VALUE', 'joined' . ' text');
define('TRUE_VALUE', true);
define('FALSE_VALUE', false);
define('NULL_VALUE', null);
echo WHOLE_VALUE, ' ', FLOAT_VALUE * 2, ' ', TEXT_VALUE, ' ', TRUE_VALUE, ' ', FALSE_VALUE === false, ' ', NULL_VALUE === null, "\n";

// Names that differ only in case are different constants.
define('Mixed_Case', 1);
define('MIXED_CASE', 2);
define('mixed_case', 3);
echo Mixed_Case, MIXED_CASE, mixed_case, ' ', defined('MiXeD_CaSe') === false, "\n";

// Names from a number, a float, true and false, and an unusual name.
define(5, 'five');
define(1.5, 'one and a half');
define(true, 'true is "1"');
define(false, 'false is ""');
define('unit price', 12);
echo constant(5), ' | ', constant('1.5'), ' | ', constant('1'), ' | ', constant(''), ' | ', constant('unit price') * 2, "\n";

// A leading `\` for constant() and defined(); true, false, null and
// PHP's own constants exist.
echo constant('\TAX_PERCENT'), defined('\TAX_PERCENT'), defined('PHP_EOL'), defined('TRUE'), constant('true') === true, constant('Null') === null, "\n";

// Read inside functions, before and after define runs.
function read_limit() {
    if (defined('LATE_LIMIT')) {
        return LATE_LIMIT . ' and ' . constant('LATE_LIMIT');
    }
    return 'not yet';
}
function make_limit() {
    define('LATE_' . 'LIMIT', 'late');
}
echo read_limit(), ', ';
make_limit();
echo read_limit(), ', ', read_limit(), "\n";

// By name, and through call_user_func.
echo call_user_func('define', 'BY_CALL', 7), call_user_func('constant', 'BY_CALL'), call_user_func('defined', 'BY_CALL'), "\n";
$define_name = 'DEFINE';
echo $define_name('BY_VARIABLE', 4), BY_VARIABLE, function_exists('constant'), "\n";

// An included file's constant, and a constant read in a loop.
include 'function_helpers.inc';
define('SCALE_' . 'DIVISOR', 8);
$scaled_total = 0;
for ($loop_index = 0; $loop_index < 1000; $loop_index++) {
    $scaled_total = $scaled_total + $loop_index / SCALE_DIVISOR + TAX_PERCENT;
}
echo $scaled_total, "\n";
