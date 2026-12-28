<?php
// Strings of a short text and a number, strings of many parts that are only
// compared with another string, and elements read into a string: each in a
// loop, with parts of every type and length.
function compare_label(string $given_label, $label_number): string
{
    $found_marks = '';
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        $found_marks .= $given_label === 'n' . $label_number ? 'y' : 'n';
        $found_marks .= $given_label !== 'n' . $label_number ? 'y' : 'n';
        $found_marks .= 'n' . $label_number === $given_label ? 'y' : 'n';
        $found_marks .= $given_label === '' . $label_number ? 'y' : 'n';
        $found_marks .= $given_label === 'eight888' . $label_number ? 'y' : 'n';
    }
    return $found_marks;
}

function compare_parts($given_text, $first_part, $second_part): string
{
    $found_marks = '';
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        $is_same = $given_text === '[' . $first_part . '] ' . $second_part . ': ' . $first_part;
        $is_other = '[' . $first_part . '] ' . $second_part . ': ' . $first_part !== $given_text;
        $found_marks .= ($is_same ? 'y' : 'n') . ($is_other ? 'y' : 'n');
    }
    return $found_marks;
}

function join_label($label_number): string
{
    $label_list = '';
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        $short_label = 'n' . $label_number;
        $long_label = 'seven77' . $label_number;
        $plain_label = '' . $label_number;
        $kept_label = $short_label;
        $short_label = 'm' . $label_number;
        $label_list .= "$short_label|$kept_label|$long_label|$plain_label,";
    }
    return $label_list;
}

function read_into_text(array $text_items): string
{
    $label_list = '';
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        $label_text = "[$text_items[name]] {$text_items['name']}: $text_items[3]";
        $label_list .= $label_text . ',';
    }
    return $label_list;
}

function name_type($given_value): string
{
    if ($given_value === (array) $given_value) { return 'array'; }
    if ($given_value === (int) $given_value) { return 'integer'; }
    if ($given_value === (float) $given_value) { return 'float'; }
    if ($given_value === (string) $given_value) { return 'string'; }
    return $given_value === null ? 'null' : ($given_value ? 'true' : 'false');
}

$part_values = [
    0, 7, 10, 99, 100, 999, 1000, 9999, 10000, 123456789, -1, -9999, PHP_INT_MAX, PHP_INT_MIN,
    1.5, -0.0, 1e100, true, false, null, '', '0', 'n', 'eleven bytes', 'a string of thirty bytes, just',
    "with a \0 byte", "\0", 'a long text of more than one hundred and twenty-eight bytes, which is what a join has room '
        . 'for before it is written, so that it goes another way than all of the short ones do',
];
foreach ($part_values as $value_index => $part_value) {
    echo $value_index, ' ', compare_label('n' . $part_value, $part_value);
    echo ' ', compare_label('n7', $part_value);
    echo ' ', compare_label('eight888' . $part_value, $part_value), "\n";
    echo join_label($part_value), "\n";
    $other_value = $part_values[($value_index * 5 + 3) % count($part_values)];
    $whole_text = '[' . $part_value . '] ' . $other_value . ': ' . $part_value;
    echo compare_parts($whole_text, $part_value, $other_value);
    echo ' ', compare_parts($whole_text . "\0", $part_value, $other_value);
    echo ' ', compare_parts($whole_text . 'x', $part_value, $other_value);
    echo ' ', compare_parts('[' . $part_value . '] ' . $other_value . ':', $part_value, $other_value);
    echo ' ', compare_parts('x' . $part_value . '] ' . $other_value . ': ' . $part_value, $part_value, $other_value);
    echo ' ', compare_parts('', $part_value, $other_value);
    echo ' ', compare_parts(17, $part_value, $other_value);
    echo ' ', compare_parts(null, $part_value, $other_value), "\n";
    echo read_into_text(['name' => $part_value, 3 => $other_value]), "\n";
}

// Parts that have a message: it is given once for each, in PHP's order.
echo compare_label('nArray', [1]), "\n";
echo compare_parts('[Array] Array: Array', [1], [2]), "\n";
echo compare_parts('no match', [1], [2]), "\n";
echo compare_parts('no match', 5, [2]), "\n";
echo join_label([1]), "\n";
echo read_into_text(['name' => [1], 3 => 4]), "\n";
echo read_into_text(['name' => 'there']), "\n";
echo read_into_text([3 => [5]]), "\n";
echo compare_parts('no match', $missing_value ?? NAN, INF), "\n";

// A comparison that is counted, and one of the parts is the string itself.
$same_count = 0;
$float_count = 0.5;
$text_value = 'n1';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $same_count += $text_value === 'n' . $turn_index;
    $float_count += $text_value === 'n' . $turn_index;
    $same_count -= $text_value !== 'n' . $turn_index;
    $text_value = 'n' . $turn_index;
    $same_count += $text_value === 'n' . $turn_index;
}
echo $same_count, ' ', $float_count, ' ', $text_value, "\n";
$top_count = PHP_INT_MAX - 1;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $top_count += $text_value === 'n' . 11;
    echo name_type($top_count), ' ';
}
echo "\n";

// Values read from arrays: of every type, by each kind of key.
$value_items = ['whole' => 5, 'float' => 2.5, 'yes' => true, 'no' => false, 'none' => null,
    'text' => 'some text', 'list' => [1, 2], 9 => 'nine', 12 => [3]];
$value_keys = array_keys($value_items);
$read_values = [];
for ($turn_index = 0; $turn_index < 18; $turn_index++) {
    $value_key = $value_keys[$turn_index % 9];
    $read_value = $value_items[$value_key];
    $known_value = $turn_index % 2 ? $value_items['text'] : $value_items['list'];
    $joined_value = $value_items['te' . 'xt'] ?? 1;
    $absent_value = $value_items['key' . $turn_index] ?? null;
    $read_values[] = [$read_value, $known_value, $joined_value, $absent_value,
        isset($value_items[$value_key]), empty($value_items[$value_key]), current($value_items),
        key($value_items), next($value_items)];
}
foreach ($read_values as $read_row) {
    foreach ($read_row as $read_value) {
        echo name_type($read_value), ':', $read_value === (array) $read_value ? count($read_value) : $read_value, ' ';
    }
    echo "\n";
}
foreach ($value_items as $value_key => $read_value) {
    echo $value_key, '=', name_type($read_value), ' ';
}
echo "\n";

// Numbers and other values of another length or type in each turn, and a
// target that shares its string, is an array, or has no value yet.
$turn_values = [7, 12345, 999, 'word', 10000, 9999, 2.5, -3, true, 0, null, 88, 'a longer word than fits'];
$kept_labels = [];
$other_label = [1];
for ($turn_index = 0; $turn_index < 26; $turn_index++) {
    $turn_value = $turn_values[$turn_index % 13];
    $next_value = $turn_values[($turn_index * 3 + 1) % 13];
    $turn_label = 'at' . $turn_value;
    $kept_labels[] = $turn_label;
    $other_label = 'at' . $next_value;
    $same_count += $turn_label === 'at' . $next_value;
    $same_count += $turn_label === 'at' . $turn_value;
    $same_count += $kept_labels[$turn_index] === '<' . $turn_value . '|' . $next_value . '|' . $turn_index . '>';
    $long_label = '<' . $turn_value . '|' . $next_value . '|' . $turn_index . '>';
    $same_count += $long_label === '<' . $turn_value . '|' . $next_value . '|' . $turn_index . '>';
    $same_count += '<' . $turn_value . '|' . $turn_index . '|' . $next_value . '>' === $long_label;
    echo $turn_label, ' ', $other_label, ' ', $long_label, ' ', $same_count, "\n";
    if ($turn_index % 5 === 4) {
        unset($turn_label);
        $other_label = [$turn_index];
    }
}
foreach ($kept_labels as $label_index => $kept_label) {
    echo $label_index, $kept_label, ' ';
}
echo "\n";
