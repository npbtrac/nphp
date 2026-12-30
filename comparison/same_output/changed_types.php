<?php
// settype (epic 20, story 1): the types it knows, written and worked
// out, on variables, elements, references and in functions.
$value_list = [null, true, false, 7, 2.5, NAN, 1e30, '3x', '', '0', [], [1, 2]];
function show_value($shown_value) {
    return gettype($shown_value) . ' ' . (is_array($shown_value) ? count($shown_value) : $shown_value) . ', ';
}
foreach (['int', 'Integer', 'float', 'double', 'string', 'bool', 'BOOLEAN', 'array', 'null'] as $type_name) {
    foreach ($value_list as $listed_value) {
        echo settype($listed_value, $type_name), show_value($listed_value);
    }
    echo "\n";
}
foreach ($value_list as $listed_value) {
    $changed_value = $listed_value;
    echo settype($changed_value, 'int'), show_value($changed_value);
    $changed_value = $listed_value;
    echo settype($changed_value, 'float'), show_value($changed_value);
    $changed_value = $listed_value;
    echo settype($changed_value, 'string'), show_value($changed_value);
    $changed_value = $listed_value;
    echo settype($changed_value, 'bool'), show_value($changed_value);
    $changed_value = $listed_value;
    echo settype($changed_value, 'array'), show_value($changed_value);
    $changed_value = $listed_value;
    echo settype($changed_value, 'NULL'), show_value($changed_value), "\n";
}
settype($new_value, 'string');
echo show_value($new_value), "\n";
// Elements, those that are new among them; the copy keeps its own.
$element_list = ['first' => '5x', 'inner' => ['1.5']];
$element_copy = $element_list;
settype($element_list['first'], 'int');
settype($element_list['inner'][0], 'float');
settype($element_list['new']['deep'], 'array');
settype($element_list[], 'string');
echo show_value($element_list['first']), show_value($element_list['inner'][0]), show_value($element_list['new']['deep']), show_value($element_list[0]), show_value($element_copy['first']), "\n";
$number_rows = [[1, '2'], [3, '4']];
foreach ($number_rows as $row_index => $number_row) { settype($number_rows[$row_index][1], 'int'); }
echo show_value($number_rows[1][1]), "\n";
// References, parameters, globals and static variables.
$whole_number = 5;
$shared_number = &$whole_number;
settype($whole_number, 'string');
echo show_value($shared_number);
function change_type(&$changed_value, $type_name) { return settype($changed_value, $type_name); }
echo change_type($whole_number, 'float'), show_value($whole_number);
function change_global() { global $whole_number; settype($whole_number, 'int'); }
change_global();
echo show_value($shared_number), "\n";
function count_turns() { static $turn_text = '0'; settype($turn_text, 'int'); $turn_text++; settype($turn_text, 'string'); return $turn_text; }
echo count_turns(), count_turns(), show_value(count_turns()), "\n";
// The type is worked out before the value is read.
$late_value = '5';
settype($late_value, $late_value = 'int');
echo show_value($late_value), "\n";
$closure_value = fn() => 1;
settype($closure_value, 'object');
echo gettype($closure_value);
settype($closure_value, 'array');
echo show_value($closure_value), "\n";
eval('$found_value = "5"; settype($found_value, "int"); echo show_value($found_value);');
echo show_value($found_value), function_exists('settype') ? 'there' : 'missing', "\n";
