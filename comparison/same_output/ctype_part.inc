<?php
function check_name($given_name) {
    return ctype_alpha($given_name) || ctype_alnum($given_name) && !ctype_digit($given_name[0]);
}
echo check_name('name') ? 1 : 0, check_name('name1') ? 1 : 0, check_name('1name') ? 1 : 0, check_name('') ? 1 : 0, "\n";
echo ctype_xdigit('00ffAA') ? 'hex' : 'other', ctype_print("a\n") ? 'print' : 'other', "\n";
echo ctype_space(9) ? 'space' : 'other', "\n";
