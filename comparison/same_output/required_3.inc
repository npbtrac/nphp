<?php
// One of the five files a turn of every_feature.php may require: a string of digits.
function work_required_3($given_number) {
    $number_text = 'r' . $given_number;
    return $number_text[1] + 2;
}
