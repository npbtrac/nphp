<?php
$subject_value = "5";
switch ($subject_value) {
    case 5:
        echo "matched int 5\n";
    case 6:
        echo "fell through\n";
        break;
    default:
        echo "default\n";
}
switch (10) {
    default:
        echo "default first\n";
        break;
    case 10:
        echo "ten\n";
}
switch (null) {
    case false:
        echo "null == false\n";
        break;
}
for ($loop_index = 0; $loop_index < 3; $loop_index++) {
    switch ($loop_index) {
        case 1:
            break 2;
        default:
            echo $loop_index, "\n";
    }
}
