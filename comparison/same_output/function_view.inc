<?php
// Included by functions.php, from the script and from inside a function: it sees
// the variables of the scope that includes it.
echo '[', $view_title, ' ', $view_count, "]\n";
$view_count = $view_count + 10;
$view_note = 'set by the view';
