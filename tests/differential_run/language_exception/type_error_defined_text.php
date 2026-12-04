<?php
// A TypeError or ArgumentCountError about a call ("called in ...") says
// "and defined" in its string form; subclasses and other messages don't.

function take_number_value(int $number_value) {}

class CustomTypeError extends TypeError {}

try {
    take_number_value("text");
} catch (TypeError $type_error) {
    echo str_replace(__FILE__, 'FILE', (string) $type_error), "\n\n";
}

$custom_error = new CustomTypeError("x, called in somewhere");
echo str_replace(__FILE__, 'FILE', (string) $custom_error), "\n\n";

$plain_error = new TypeError("x, called in somewhere");
echo str_replace(__FILE__, 'FILE', (string) $plain_error), "\n\n";

$count_error = new ArgumentCountError("y, called in elsewhere");
echo str_replace(__FILE__, 'FILE', (string) $count_error), "\n\n";

$other_error = new TypeError("no call place");
echo str_replace(__FILE__, 'FILE', (string) $other_error), "\n";
