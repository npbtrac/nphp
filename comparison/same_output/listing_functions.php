<?php
// get_included_files, get_required_files, get_defined_functions and
// get_defined_constants, epic 18 (#128), story 6.
define('FIRST_CONSTANT', 1); const HALF_CONSTANT = 2.5; define('LIST_CONSTANT', [1]);
function show_files() { foreach (get_included_files() as $file_path) { echo read_file_name($file_path), ' '; } echo count(get_required_files()), "\n"; }
function read_file_name($file_path) { $name_text = ''; for ($byte_index = 0; isset($file_path[$byte_index]); $byte_index++) { $name_text = $file_path[$byte_index] === '/' ? '' : $name_text . $file_path[$byte_index]; } return $name_text; }
show_files();
include 'listing_part_1.inc'; include_once 'listing_part_2.inc'; include 'listing_part_1.inc'; include_once 'listing_part_1.inc'; show_files();
$file_name = 'listing_part_3.inc'; include __DIR__ . '/' . $file_name; include_once $file_name; show_files();
echo get_required_files() === get_included_files() ? 'same' : 'differs', get_included_files()[0] === __FILE__ ? 'first' : 'not first', "\n";

show_values(get_defined_functions()['user']);
eval('function Declared_By_Eval() {} const EVAL_CONSTANT = 5; echo count(get_included_files()), "\n";');
show_values(get_defined_functions()['user']); echo isset(get_defined_functions()['internal'][30]) ? 'many' : 'few', "\n";
get_defined_functions(true); get_defined_functions(null); get_defined_functions(false);

show_values(get_defined_constants(true)['user'], get_defined_constants()['FIRST_CONSTANT'], get_defined_constants(false)['LIST_CONSTANT']);
$grouped_list = get_defined_constants(true); echo $grouped_list['Core']['E_ALL'], $grouped_list['standard']['EXTR_SKIP'], $grouped_list['Core']['PHP_INT_MAX'], isset($grouped_list['user']['E_ALL']) ? 'set' : 'not set', "\n";
get_defined_constants(null);
function count_again() { return count(get_defined_constants(true)['user']) . count(get_included_files()) . count(get_defined_functions()['user']); } echo count_again(), "\n";

function show_values()
{
    foreach (func_get_args() as $given_value) { show_value($given_value); echo "\n"; }
}

function show_value($given_value)
{
    if ($given_value === null) { echo 'null'; } elseif ($given_value === true) { echo 'true'; } elseif ($given_value === false) { echo 'false'; }
    elseif ($given_value === (array) $given_value) { echo '['; foreach ($given_value as $item_key => $item_value) { show_value($item_key); echo '=>'; show_value($item_value); echo ', '; } echo ']'; }
    elseif ($given_value === (int) $given_value) { echo 'int ', $given_value; } elseif ($given_value === (float) $given_value) { echo 'float ', $given_value; } else { echo '"', $given_value, '"'; }
}
