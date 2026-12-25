<?php
// Functions a run declares (inside an if, a loop or a function) are
// found by their names and listed after those of the file's top level.
function first_listed() { return 'first'; }
if (rand(1, 1) == 1) {
    function chosen_listed() { return 'one'; }
} else {
    function chosen_listed() { return 'two'; }
}
function second_listed() {
    function inner_listed() { return 'inner'; }
    return 'second';
}
function show_listed() {
    foreach (get_defined_functions()['user'] as $listed_name) {
        echo $listed_name, ' ';
    }
    echo "\n";
}
show_listed();
echo second_listed(), "\n";
show_listed();
for ($turn_number = 0; $turn_number < 2; $turn_number++) {
    if ($turn_number == 1) {
        function loop_listed() { return 'loop'; }
    }
    echo function_exists('loop_listed') ? 'there' : 'not yet', "\n";
}
show_listed();
$function_name = 'chosen_listed';
echo $function_name(), ' ', chosen_listed(), ' ', call_user_func('chosen_listed'), "\n";
echo call_user_func_array('inner_listed', []), ' ', call_user_func('loop_listed'), "\n";
$function_name = 'inner_listed';
echo $function_name(), "\n";
echo count(get_defined_functions()['user']), "\n";
echo count(get_defined_functions(true)['user']), "\n";
