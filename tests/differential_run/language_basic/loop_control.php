<?php
for ($loop_index = 0; $loop_index < 10; $loop_index++) {
    if ($loop_index == 2) {
        continue;
    }
    if ($loop_index == 6) {
        break;
    }
    echo $loop_index;
}
echo "\n";
$count_value = 3;
while ($count_value > 0) {
    echo $count_value--;
}
echo "\n";
do {
    echo "once\n";
} while (false);
for ($outer_index = 0; $outer_index < 3; $outer_index++) {
    for ($inner_index = 0; $inner_index < 3; $inner_index++) {
        if ($inner_index == 1) {
            continue 2;
        }
        if ($outer_index == 2) {
            break 2;
        }
        echo $outer_index, $inner_index, " ";
    }
}
echo "\n";
if ($count_value):
    echo "alt if\n";
elseif ($count_value === 0):
    echo "alt elseif\n";
else:
    echo "alt else\n";
endif;
while ($count_value < 2):
    echo $count_value++;
endwhile;
echo "\n";
for ($first_value = 0, $second_value = 10; $first_value < 3; $first_value++, $second_value--);
var_dump($first_value, $second_value);
