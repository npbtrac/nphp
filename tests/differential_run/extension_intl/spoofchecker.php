<?php
// Spoofchecker with inputs whose results don't depend on the ICU version:
// the default checks, setChecks(), the restriction levels, allowed
// characters and locales, confusables, the by-reference error codes, and
// the warnings and errors of bad arguments.
$default_checker = new Spoofchecker();
var_dump($default_checker->isSuspicious('example.com'));
var_dump($default_checker->isSuspicious("pаypal.com", $error_code), $error_code);
var_dump($default_checker->isSuspicious("\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}", $error_code), $error_code);
var_dump($default_checker->isSuspicious("a\u{200b}b", $error_code), $error_code);
var_dump($default_checker->isSuspicious("\xff\xfe", $error_code), $error_code);
var_dump($default_checker->isSuspicious('', $error_code), $error_code);

var_dump($default_checker->areConfusable('hello', 'he11o', $error_code), $error_code);
var_dump($default_checker->areConfusable('paypal', "pаypal", $error_code), $error_code);
var_dump($default_checker->areConfusable('abc', 'xyz', $error_code), $error_code);
var_dump($default_checker->areConfusable("a\0b", "a\0b"));

// Laravel's email:spoof rule (egulias/email-validator).
$email_checker = new Spoofchecker();
$email_checker->setChecks(Spoofchecker::SINGLE_SCRIPT);
var_dump($email_checker->isSuspicious('user@example.com'));
var_dump($email_checker->isSuspicious("u\u{0455}er@example.com"));
var_dump($email_checker->isSuspicious('admin@exam' . "\u{0440}" . 'le.com'));

$default_checker->setChecks(Spoofchecker::INVISIBLE);
var_dump($default_checker->isSuspicious("a\u{0301}\u{0301}", $error_code), $error_code);
var_dump($default_checker->areConfusable('a', 'a'));
$default_checker->setChecks(Spoofchecker::SINGLE_SCRIPT_CONFUSABLE | Spoofchecker::MIXED_SCRIPT_CONFUSABLE | Spoofchecker::WHOLE_SCRIPT_CONFUSABLE);
var_dump($default_checker->areConfusable('scope', "\u{0455}\u{0441}\u{043e}\u{0440}\u{0435}", $error_code), $error_code);
$default_checker->setChecks(1 << 20);
$default_checker->setChecks(0);
var_dump($default_checker->isSuspicious("pаypal"));

$level_checker = new Spoofchecker();
foreach ([Spoofchecker::ASCII, Spoofchecker::SINGLE_SCRIPT_RESTRICTIVE, Spoofchecker::HIGHLY_RESTRICTIVE, Spoofchecker::MODERATELY_RESTRICTIVE, Spoofchecker::MINIMALLY_RESTRICTIVE, Spoofchecker::UNRESTRICTIVE] as $restriction_level) {
    $level_checker->setRestrictionLevel($restriction_level);
    var_dump($level_checker->isSuspicious('café', $error_code), $error_code);
    var_dump($level_checker->isSuspicious("abc\u{03b1}", $error_code), $error_code);
}
foreach ([0, 1, Spoofchecker::ASCII + 1, -1] as $bad_level) {
    try {
        $level_checker->setRestrictionLevel($bad_level);
    } catch (ValueError $value_error) {
        echo get_class($value_error), ': ', $value_error->getMessage(), "\n";
    }
}

$chars_checker = new Spoofchecker();
$chars_checker->setAllowedChars('[a-z]');
var_dump($chars_checker->isSuspicious('abc', $error_code), $error_code);
var_dump($chars_checker->isSuspicious('ABC', $error_code), $error_code);
$chars_checker->setAllowedChars('[a-z]', Spoofchecker::IGNORE_SPACE | Spoofchecker::CASE_INSENSITIVE);
var_dump($chars_checker->isSuspicious('ABC'));
$chars_checker->setAllowedChars('[ a - c ]', Spoofchecker::IGNORE_SPACE);
var_dump($chars_checker->isSuspicious('abd'));
$chars_checker->setAllowedChars('[a-z]', Spoofchecker::IGNORE_SPACE | Spoofchecker::ADD_CASE_MAPPINGS);
$chars_checker->setAllowedChars('[a-z]', Spoofchecker::IGNORE_SPACE | Spoofchecker::SIMPLE_CASE_INSENSITIVE);
foreach ([['', 0], ['abc', 0], ['[abc', 0], ['abc]', 0], ["[\xff]", 0], ['[[:Bogus:]]', 0], ['[z-a]', 0], ['[a]', Spoofchecker::CASE_INSENSITIVE], ['[a]', 99]] as [$chars_pattern, $pattern_option]) {
    try {
        $chars_checker->setAllowedChars($chars_pattern, $pattern_option);
        echo "accepted\n";
    } catch (ValueError $value_error) {
        echo get_class($value_error), ': ', $value_error->getMessage(), "\n";
    }
}

$locale_checker = new Spoofchecker();
$locale_checker->setAllowedLocales('en_US');
var_dump($locale_checker->isSuspicious('hello', $error_code), $error_code);
var_dump($locale_checker->isSuspicious("\u{043f}\u{0440}\u{0438}", $error_code), $error_code);
$locale_checker->setAllowedLocales('en_US, ru_RU');
var_dump($locale_checker->isSuspicious("\u{043f}\u{0440}\u{0438}", $error_code), $error_code);
$locale_checker->setAllowedLocales('');
$locale_checker->setAllowedLocales("en\0garbage");
var_dump($locale_checker->isSuspicious('hello'));

// References to properties and array elements, and arguments of other
// types. (nphp doesn't coerce through references held by typed
// properties yet, so none is used here.)
class ErrorHolder
{
    public $error_code = 'unset';
}
$error_holder = new ErrorHolder();
$reference_checker = new Spoofchecker();
var_dump($reference_checker->areConfusable('a', 'a', $error_holder->error_code), $error_holder->error_code);
$error_items = ['first' => null];
var_dump($reference_checker->isSuspicious("pаypal", $error_items['first']), $error_items);
$number_value = 123;
var_dump($reference_checker->isSuspicious($number_value, $number_value), $number_value);
try {
    $default_checker->isSuspicious([]);
} catch (TypeError $type_error) {
    echo get_class($type_error), ': ', $type_error->getMessage(), "\n";
}

// Construction, clones and subclasses.
try {
    $default_checker->__construct();
} catch (Error $construct_error) {
    echo get_class($construct_error), ': ', $construct_error->getMessage(), "\n";
}
$cloned_checker = clone $email_checker;
var_dump($cloned_checker->isSuspicious("u\u{0455}er@example.com"));
$cloned_checker->setChecks(Spoofchecker::INVISIBLE);
var_dump($cloned_checker->isSuspicious("u\u{0455}er"), $email_checker->isSuspicious("u\u{0455}er"));

class LazyChecker extends Spoofchecker
{
    public function __construct()
    {
    }
}
$lazy_checker = new LazyChecker();
foreach (['isSuspicious' => ['x'], 'areConfusable' => ['x', 'y'], 'setChecks' => [1], 'setAllowedLocales' => ['en'], 'setRestrictionLevel' => [Spoofchecker::ASCII], 'setAllowedChars' => ['[a]']] as $method_name => $call_arguments) {
    try {
        $lazy_checker->$method_name(...$call_arguments);
    } catch (Error $lazy_error) {
        echo $method_name, ': ', get_class($lazy_error), ': ', $lazy_error->getMessage(), "\n";
    }
}
try {
    clone $lazy_checker;
} catch (Error $clone_error) {
    echo get_class($clone_error), ': ', $clone_error->getMessage(), "\n";
}
try {
    serialize($default_checker);
} catch (Exception $serialize_error) {
    echo get_class($serialize_error), ': ', $serialize_error->getMessage(), "\n";
}
var_dump(intl_get_error_code());
var_dump((new ReflectionClass('Spoofchecker'))->getConstants());
