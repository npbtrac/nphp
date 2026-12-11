<?php
// Epic 16, story 2: an error that no one catches ends the script with
// PHP's report, its stack trace and exit status 255, after what the
// script printed.
function share_total($total_value, $part_count) {
    return $total_value / $part_count;
}
function share_twice($total_value, $label_text) {
    echo $label_text, share_total($total_value, 2), "\n";
    return share_total($total_value, 0);
}
error_log('to the error output', 4);
echo "before\n";
share_twice(10, 'half: ');
echo "never printed\n";
