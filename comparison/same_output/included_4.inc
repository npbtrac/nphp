<?php
// One of the five files a turn of every_feature.php may include: a choice.
return match (true) {
    $included_number < 300000 => 3,
    $included_number < 600000 => 6,
    default => 9,
};
