<?php
declare(strict_types=1);
// ctype (epic 34, story 3) in every place a script can call it: at the top
// of a file with strict types, in a function, in an included file, in
// eval, by a name worked out, with the script's own handler for the
// deprecations, and with values it does not take.
function take_message($error_level, $error_message, $file_name, $line_number) {
    echo '[', $error_level, ' ', $error_message, ' ', $line_number, "]\n";
    return true;
}
function count_digits($given_text) {
    $digit_count = 0;
    for ($text_index = 0; isset($given_text[$text_index]); $text_index++) {
        if (ctype_digit($given_text[$text_index])) {
            $digit_count++;
        }
    }
    return $digit_count;
}
echo ctype_digit('0123456789') ? 'digits' : 'no digits', "\n";
echo count_digits('a1b22c333'), "\n";
echo ctype_digit(5) ? 'yes' : 'no', "\n";
include 'ctype_part.inc';
eval('echo ctype_upper("ABC") ? "yes" : "no", ctype_upper(65) ? "yes" : "no", "\n";');
set_error_handler('take_message');
echo ctype_alpha(65) ? 'yes' : 'no', "\n";
echo ctype_alpha(null) ? 'yes' : 'no', "\n";
echo @ctype_alpha([]) ? 'yes' : 'no', "\n";
foreach (['alnum', 'alpha', 'cntrl', 'digit', 'lower', 'graph', 'print', 'punct', 'space', 'upper', 'xdigit'] as $kind_name) {
    $function_name = 'ctype_' . $kind_name;
    echo $kind_name, ' ', is_callable($function_name) ? 1 : 0;
    foreach (['a', 'F', '0', ' ', "\n", '~', "\x7f", "\x80", ''] as $given_text) {
        echo ' ', $function_name($given_text) ? 1 : 0, call_user_func($function_name, $given_text . 'a') ? 1 : 0;
    }
    echo ' ', $function_name(48) ? 1 : 0, "\n";
}
// What it gives, as a value and as a condition.
$given_answer = ctype_digit('1') + 0 ?: 'none';
echo $given_answer, ctype_digit('x') === false ? ' false' : ' other', "\n";
echo ctype_digit('1') && !ctype_digit('x') || ctype_alpha('1') ? 'right' : 'wrong', "\n";
$answer_items = [ctype_space(' '), 'letters' => ctype_alpha('ab'), ctype_punct('ab')];
echo $answer_items[0] ? 1 : 0, $answer_items['letters'] ? 1 : 0, $answer_items[1] ? 1 : 0, "\n";
// The value stays as it was.
$whole_number = 53;
$kept_answer = ctype_digit($whole_number);
echo $whole_number === 53 ? 'kept' : 'changed', "\n";
ctype_digit('1', '2');
