<?php
// A variable found by a name that is an array, or NAN: the name is made a
// string once, with one warning, however the variable is written.
$name_list = ['a', 'b'];
$Array = 'x';
$$name_list .= 'y';
echo $Array, "\n";
$Array = 5;
$$name_list++;
echo $Array, "\n";
++$$name_list;
echo $Array, "\n";
$$name_list--;
echo $Array, "\n";
$$name_list += 2;
echo $Array, "\n";
$$name_list *= 3;
echo $Array, "\n";
echo $$name_list++, ' ', --$$name_list, "\n";
$Array = [1];
$$name_list[] = 5;
echo count($Array), "\n";
$$name_list[1] = 7;
echo $Array[1], "\n";
$$name_list['k']['m'] = 3;
echo count($Array), ' ', $Array['k']['m'], "\n";
$$name_list['k']['m'] += 4;
echo $Array['k']['m'], "\n";
$$name_list['k']['m']++;
echo $Array['k']['m'], "\n";
unset($$name_list['k']);
echo count($Array), "\n";
$$name_list[0] += 4;
echo $Array[0], "\n";
$$name_list[0] .= 'z';
echo $Array[0], "\n";
$$name_list[0]++;
echo $Array[0], "\n";
$$name_list = 7;
echo $Array, "\n";
echo $$name_list, "\n";
echo isset($$name_list) ? "set\n" : "not set\n";

// The name is read where PHP reads it: after the key and the value.
function give_key($key_text) {
    echo "key $key_text\n";
    return $key_text;
}
$Array = [];
$$name_list[give_key('first')] = give_key('second');
echo count($Array), ' ', $Array['first'], "\n";
$$name_list[give_key('third')] .= give_key('fourth');
echo count($Array), "\n";

// NAN as a name.
$float_name = NAN;
$$float_name = 1;
$$float_name .= 'z';
echo $NAN, "\n";
$$float_name = [];
$$float_name[] = 4;
$$float_name[0] += 2;
echo count($NAN), ' ', $NAN[0], "\n";

// Names that give no warning stay as they were.
$text_name = 'plain_value';
$$text_name = 3;
$$text_name += 4;
$$text_name .= '!';
echo $plain_value, "\n";
$number_name = 12;
$$number_name = [1];
$$number_name[] = 2;
echo count(${12}), "\n";
$empty_name = null;
$$empty_name = 'none';
$$empty_name .= '?';
echo ${''}, "\n";
// The name changes while the statement runs.
$moving_name = 'first_place';
$first_place = [];
$second_place = [];
$$moving_name[$moving_name = 'second_place'] = 1;
echo count($first_place), ' ', count($second_place), "\n";
