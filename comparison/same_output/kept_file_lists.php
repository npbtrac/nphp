<?php
// The list get_included_files gives is kept between calls: a script that
// changes the one it was given changes its own copy only, and a file
// included after a call is in the next call's list.
function read_file_name($file_path)
{
    $name_text = '';
    for ($byte_index = 0; isset($file_path[$byte_index]); $byte_index++) {
        $name_text = $file_path[$byte_index] === '/' ? '' : $name_text . $file_path[$byte_index];
    }
    return $name_text;
}
function show_file_names($file_list)
{
    foreach ($file_list as $file_key => $file_path) {
        echo $file_key, ':', isset($file_path[0]) ? read_file_name($file_path) : $file_path, ' ';
    }
    echo count($file_list), "\n";
}
function change_file_list()
{
    $file_list = get_included_files();
    $file_list[] = 'added';
    $file_list[0] = 'changed';
    unset($file_list[1]);
    return $file_list;
}
$first_list = get_included_files();
$second_list = get_required_files();
echo $first_list === $second_list ? 'same' : 'differs', "\n";
$first_list[] = 'mine';
show_file_names($first_list);
show_file_names($second_list);
show_file_names(get_included_files());
show_file_names(change_file_list());
show_file_names(get_included_files());
include 'listing_part_1.inc';
show_file_names(get_included_files());
show_file_names($second_list);
$third_list = get_required_files();
include_once 'listing_part_1.inc';
echo $third_list === get_included_files() ? 'same' : 'differs', "\n";
include_once 'listing_part_2.inc';
echo $third_list === get_included_files() ? 'same' : 'differs', "\n";
show_file_names(change_file_list());
eval('show_file_names(get_included_files()); $eval_list = get_required_files(); $eval_list[0] = 5;');
show_file_names(get_included_files());
$list_total = 0;
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $turn_list = $turn_index % 2 ? get_included_files() : get_required_files();
    $turn_list[$turn_index] = $turn_index;
    $list_total += count($turn_list) + count(get_included_files());
}
echo $list_total, ' ', next($third_list) === false ? 'end' : 'more', ' ', key($third_list), "\n";
echo current(get_included_files()) === __FILE__ ? 'first' : 'not first', "\n";
