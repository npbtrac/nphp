<?php
// ctype (epic 34, story 3): the 11 functions on every byte, on strings of
// each kind, on whole numbers and on values of the other types.
error_reporting(E_ALL & ~E_DEPRECATED);
function show_kinds($given_value) {
    echo ctype_alnum($given_value) ? '1' : '0',
        ctype_alpha($given_value) ? '1' : '0',
        ctype_cntrl($given_value) ? '1' : '0',
        ctype_digit($given_value) ? '1' : '0',
        ctype_lower($given_value) ? '1' : '0',
        ctype_graph($given_value) ? '1' : '0',
        ctype_print($given_value) ? '1' : '0',
        ctype_punct($given_value) ? '1' : '0',
        ctype_space($given_value) ? '1' : '0',
        ctype_upper($given_value) ? '1' : '0',
        ctype_xdigit($given_value) ? '1' : '0', "\n";
}
// Every byte alone, then between two letters, digits and dots.
$byte_items = [
    "\x00", "\x01", "\x02", "\x03", "\x04", "\x05", "\x06", "\x07",
    "\x08", "\x09", "\x0a", "\x0b", "\x0c", "\x0d", "\x0e", "\x0f",
    "\x10", "\x11", "\x12", "\x13", "\x14", "\x15", "\x16", "\x17",
    "\x18", "\x19", "\x1a", "\x1b", "\x1c", "\x1d", "\x1e", "\x1f",
    "\x20", "\x21", "\x22", "\x23", "\x24", "\x25", "\x26", "\x27",
    "\x28", "\x29", "\x2a", "\x2b", "\x2c", "\x2d", "\x2e", "\x2f",
    "\x30", "\x31", "\x32", "\x33", "\x34", "\x35", "\x36", "\x37",
    "\x38", "\x39", "\x3a", "\x3b", "\x3c", "\x3d", "\x3e", "\x3f",
    "\x40", "\x41", "\x42", "\x43", "\x44", "\x45", "\x46", "\x47",
    "\x48", "\x49", "\x4a", "\x4b", "\x4c", "\x4d", "\x4e", "\x4f",
    "\x50", "\x51", "\x52", "\x53", "\x54", "\x55", "\x56", "\x57",
    "\x58", "\x59", "\x5a", "\x5b", "\x5c", "\x5d", "\x5e", "\x5f",
    "\x60", "\x61", "\x62", "\x63", "\x64", "\x65", "\x66", "\x67",
    "\x68", "\x69", "\x6a", "\x6b", "\x6c", "\x6d", "\x6e", "\x6f",
    "\x70", "\x71", "\x72", "\x73", "\x74", "\x75", "\x76", "\x77",
    "\x78", "\x79", "\x7a", "\x7b", "\x7c", "\x7d", "\x7e", "\x7f",
    "\x80", "\x81", "\x82", "\x83", "\x84", "\x85", "\x86", "\x87",
    "\x88", "\x89", "\x8a", "\x8b", "\x8c", "\x8d", "\x8e", "\x8f",
    "\x90", "\x91", "\x92", "\x93", "\x94", "\x95", "\x96", "\x97",
    "\x98", "\x99", "\x9a", "\x9b", "\x9c", "\x9d", "\x9e", "\x9f",
    "\xa0", "\xa1", "\xa2", "\xa3", "\xa4", "\xa5", "\xa6", "\xa7",
    "\xa8", "\xa9", "\xaa", "\xab", "\xac", "\xad", "\xae", "\xaf",
    "\xb0", "\xb1", "\xb2", "\xb3", "\xb4", "\xb5", "\xb6", "\xb7",
    "\xb8", "\xb9", "\xba", "\xbb", "\xbc", "\xbd", "\xbe", "\xbf",
    "\xc0", "\xc1", "\xc2", "\xc3", "\xc4", "\xc5", "\xc6", "\xc7",
    "\xc8", "\xc9", "\xca", "\xcb", "\xcc", "\xcd", "\xce", "\xcf",
    "\xd0", "\xd1", "\xd2", "\xd3", "\xd4", "\xd5", "\xd6", "\xd7",
    "\xd8", "\xd9", "\xda", "\xdb", "\xdc", "\xdd", "\xde", "\xdf",
    "\xe0", "\xe1", "\xe2", "\xe3", "\xe4", "\xe5", "\xe6", "\xe7",
    "\xe8", "\xe9", "\xea", "\xeb", "\xec", "\xed", "\xee", "\xef",
    "\xf0", "\xf1", "\xf2", "\xf3", "\xf4", "\xf5", "\xf6", "\xf7",
    "\xf8", "\xf9", "\xfa", "\xfb", "\xfc", "\xfd", "\xfe", "\xff",
];
foreach ($byte_items as $byte_text) {
    show_kinds($byte_text);
    show_kinds('ab' . $byte_text . 'cd');
    show_kinds('12' . $byte_text);
    show_kinds($byte_text . '..');
}
foreach ([
    '', '0', '00', ' ', '  ', "\0", 'abc', 'ABC', 'aBc', 'a1', '1234567890123456789012345678901234567890',
    'abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz', 'abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz1',
    "abcdefghijklmnopqrstuvwxyz\n", '1.5', '-1', '+1', '1e5', 'é', 'DEADbeef', 'xyz', "\t\n\v\f\r ", '!?', '! ?',
] as $given_text) {
    show_kinds($given_text);
}
// A whole number from -128 to 255 is the code of a character.
for ($given_number = -300; $given_number < 300; $given_number++) {
    show_kinds($given_number);
}
foreach ([PHP_INT_MAX, PHP_INT_MIN, 1000, -1000, null, true, false, 0.0, 53.0, 1.5, [], ['a'], ['5']] as $given_value) {
    show_kinds($given_value);
}
// The deprecation of each type, with the call's place.
error_reporting(E_ALL);
echo ctype_alnum(5) ? 'yes' : 'no', "\n";
echo ctype_alpha(null) ? 'yes' : 'no', "\n";
echo ctype_cntrl(1.5) ? 'yes' : 'no', "\n";
echo ctype_digit(true) ? 'yes' : 'no', "\n";
echo ctype_lower([]) ? 'yes' : 'no', "\n";
echo ctype_graph(-5) ? 'yes' : 'no', "\n";
echo ctype_print(300) ? 'yes' : 'no', "\n";
echo ctype_punct(65) ? 'yes' : 'no', "\n";
echo ctype_space(32) ? 'yes' : 'no', "\n";
echo ctype_upper(false) ? 'yes' : 'no', "\n";
echo ctype_xdigit(-300) ? 'yes' : 'no', "\n";
// Written in other ways: upper case, by names, in a function, in eval.
echo CTYPE_Digit('12') ? 'yes' : 'no', ctype_digit(text: '1a') ? 'yes' : 'no', "\n";
$found_name = 'ctype_alpha';
echo $found_name('ab') ? 'yes' : 'no', call_user_func('ctype_upper', 'AB') ? 'yes' : 'no',
    call_user_func_array('ctype_lower', ['aB']) ? 'yes' : 'no', "\n";
eval('echo ctype_space(" ") ? "yes" : "no", ctype_punct("a") ? "yes" : "no", ctype_digit(7) ? "yes" : "no", "\n";');
$checked_text = '42';
$is_number = ctype_digit($checked_text);
$is_word = !ctype_alpha($checked_text) && ctype_alnum($checked_text . 'x');
echo $is_number === true ? 'yes' : 'no', $is_word === true ? 'yes' : 'no', $checked_text, "\n";
echo function_exists('ctype_graph') ? 'yes' : 'no', extension_loaded('CType') ? 'yes' : 'no', "\n";
foreach (get_extension_funcs('ctype') as $function_name) {
    echo $function_name, ' ';
}
echo "\n";
ctype_digit();
