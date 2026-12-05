<?php
// Transliterator with built-in IDs and simple rules whose output doesn't
// depend on the ICU version.
$upper = Transliterator::create('Any-Upper');
var_dump(get_class($upper), $upper->id, $upper->transliterate('hello wörld'));
var_dump($upper->transliterate('hello', 1, 3));
var_dump($upper->transliterate('hello', 2));
var_dump(transliterator_transliterate($upper, 'abc'));
var_dump(transliterator_transliterate('Any-Lower', 'ÀBC'));
var_dump(transliterator_transliterate('Latin-ASCII', 'Ærøskøbing café'));
var_dump(transliterator_transliterate('NFD; [:Nonspacing Mark:] Remove; NFC', 'Ångström naïve'));

$rules = Transliterator::createFromRules('a > b; c > dd;');
var_dump($rules->id, $rules->transliterate('abcabc'));
$reverse = Transliterator::createFromRules('a <> b;', Transliterator::REVERSE);
var_dump($reverse->transliterate('aabb'));

$inverse = Transliterator::create('Any-Upper')->createInverse();
var_dump($inverse->id);
$forward = transliterator_create('Latin-ASCII');
var_dump(transliterator_get_error_code($forward), transliterator_get_error_message($forward));

var_dump(Transliterator::create('Bogus-Id'), intl_get_error_code(), intl_get_error_message());
var_dump(Transliterator::createFromRules('a > ;;; [', Transliterator::FORWARD) === null, intl_get_error_code());
var_dump(transliterator_transliterate('Bogus-Id', 'abc'), intl_get_error_code());

var_dump($upper->transliterate('abc', 1, 10), $upper->getErrorCode(), $upper->getErrorMessage());
var_dump($upper->transliterate("\xff"), $upper->getErrorCode(), $upper->getErrorMessage());
foreach ([[-1, 2], [0, -2], [3, 2]] as [$start, $end]) {
    try {
        $upper->transliterate('abcdef', $start, $end);
    } catch (ValueError $exception) {
        echo get_class($exception), ': ', $exception->getMessage(), "\n";
    }
}
try {
    transliterator_transliterate($upper, 'abcdef', 3, 2);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    Transliterator::create('Any-Upper', 5);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    new Transliterator();
} catch (Error $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

$copy = clone $upper;
var_dump($copy->id, $copy->transliterate('copy'));
$ids = Transliterator::listIDs();
var_dump(is_array($ids), in_array('Any-Latin', $ids, true), in_array('Latin-ASCII', $ids, true));
