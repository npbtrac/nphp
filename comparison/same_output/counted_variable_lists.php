<?php
// count(get_defined_vars()) counts the variables where they are: it must
// give what the array's count gives, whatever the scope holds.
function count_plain_names($first_value, $second_value)
{
    $third_value = $first_value + $second_value;
    return count(get_defined_vars());
}
function count_missing_names($first_value)
{
    if ($first_value > 5) {
        $late_value = 1;
    }
    $counted_before = count(get_defined_vars());
    $other_value = 2;
    unset($first_value);
    return $counted_before * 10 + sizeof(get_defined_vars());
}
function count_made_names($given_items)
{
    $made_count = extract($given_items);
    $name_text = 'made_' . $made_count;
    $$name_text = 5;
    $listed_items = get_defined_vars();
    return count(get_defined_vars()) * 100 + count($listed_items);
}
function count_no_names()
{
    return count(get_defined_vars());
}
function count_number_names()
{
    $number_items = ['5' => 1, '05' => 2, 'plain_name' => 3];
    $taken_count = extract($number_items, EXTR_PREFIX_ALL, 'kept');
    return count(get_defined_vars()) * 10 + $taken_count;
}
echo count_plain_names(1, 2), "\n";
echo count_missing_names(3), ' ', count_missing_names(9), "\n";
echo count_made_names(['one_name' => 1, 'two_name' => 2]), "\n";
echo count_made_names([]), "\n";
echo count_no_names(), "\n";
echo count_number_names(), "\n";
$script_value = 1;
$counted_here = count(get_defined_vars());
echo $counted_here === count(get_defined_vars()) - 1 ? 'same' : 'other', "\n";
$name_text = 'script_made';
$$name_text = 2;
echo count(get_defined_vars()) - $counted_here, "\n";
echo count(get_defined_vars(), COUNT_RECURSIVE) >= count(get_defined_vars()) ? 'deep' : 'flat', "\n";
