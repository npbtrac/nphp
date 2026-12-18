<?php
// One of the five files a turn of every_feature.php may require: a choice.
function work_required_4($given_number) {
    switch ($given_number % 3) {
        case 0:
            return 5;
        case 1:
            return $given_number & 0xF;
    }
    return 7;
}
