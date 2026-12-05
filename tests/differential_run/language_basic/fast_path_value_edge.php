<?php
// The engine's fast paths for assignments, `foreach` by value, `.`,
// `===`, `isset()`/`empty()` of elements and `global`: values other
// than scalars, temporaries read in loops, destructors and references.

class NoisyItem
{
    public function __construct(public string $item_name)
    {
    }

    public function __destruct()
    {
        echo "destroy {$this->item_name}\n";
    }
}

// Assignments of strings, arrays and objects, then overwrites.
$text_value = "abc";
$copied_text = $text_value;
$copied_text .= "d";
var_dump($text_value, $copied_text);
$list_value = [1, [2, 3]];
$copied_list = $list_value;
$copied_list[1][] = 4;
var_dump($list_value, $copied_list);
$first_item = new NoisyItem("first");
$item_copy = $first_item;
$first_item = 5;
echo "still alive\n";
$item_copy = null;
echo "after release\n";
$shared_item = new NoisyItem("shared");
$reference_target = 1;
$reference_alias = &$reference_target;
$reference_alias = $shared_item;
var_dump($reference_target === $shared_item);
unset($reference_alias, $reference_target, $shared_item);

// `foreach` by value: keys, nested arrays, objects, changes while looping.
$mixed_map = ['a' => "x", 7 => [1, 2], 'obj' => new NoisyItem("in array"), 'n' => null, 'f' => 1.5];
foreach ($mixed_map as $map_key => $map_value) {
    echo $map_key, " => ", is_object($map_value) ? get_class($map_value) : json_encode($map_value), "\n";
}
foreach ($mixed_map as $map_value) {
    $mixed_map[] = "added";
}
echo count($mixed_map), "\n";
$growing_list = [1, 2, 3];
foreach ($growing_list as $list_index => $list_value) {
    unset($growing_list[$list_index + 1]);
    echo $list_index, ":", $list_value, " ";
}
echo "\n";
$mixed_map = null;
echo "map released\n";
foreach ([new NoisyItem("loop 1"), new NoisyItem("loop 2")] as $loop_item) {
    echo "visit {$loop_item->item_name}\n";
}
echo "after loop\n";
unset($loop_item);

// `.` with strings, ints and other values; a temporary read in a loop.
$suffix_text = "-" . 42;
for ($round_index = 0; $round_index < 3; $round_index++) {
    $joined_text = "item " . $round_index . $suffix_text . (PHP_INT_MAX - $round_index) . -7;
    echo $joined_text, "\n";
}
echo "f" . 1.5 . true . null . false, "\n";
$stringable_item = new class {
    public function __toString(): string
    {
        return "stringable";
    }
};
echo "obj: " . $stringable_item, "\n";

// `===` and `!==` on strings and other values.
$left_text = "10";
var_dump($left_text === "10", $left_text !== "10", $left_text === "1e1", $left_text === 10, "" === "");

// `isset()` and `empty()` of elements and variables.
$check_map = ['zero' => "0", 'empty' => "", 'null' => null, 'list' => [], 'full' => [0], 'float' => 0.0, 'nan' => NAN, 'obj' => new stdClass()];
foreach (['zero', 'empty', 'null', 'list', 'full', 'float', 'nan', 'obj', 'missing'] as $check_key) {
    var_dump(isset($check_map[$check_key]), empty($check_map[$check_key]));
}
var_dump(isset($never_set), empty($never_set), isset($check_map['zero'][0]), empty($check_map['zero'][0]));
var_dump(isset($check_map['list']['x']['y']), empty($check_map['full'][0]));

// `global` after the global variables changed.
$global_counter = 1;
function bump_global_counter(): int
{
    global $global_counter, $late_global;
    $global_counter++;
    $late_global = ($late_global ?? 0) + 10;
    return $global_counter;
}
echo bump_global_counter(), " ", bump_global_counter(), " ", $late_global, "\n";
unset($global_counter);
echo bump_global_counter(), " ", $late_global, "\n";
$GLOBALS['created_by_globals'] = "made";
function read_created_global(): string
{
    global $created_by_globals;
    return $created_by_globals;
}
echo read_created_global(), "\n";
echo "end\n";
