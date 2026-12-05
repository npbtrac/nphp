<?php
// intl's error state and settings, Locale's default locale, Normalizer.
var_dump(intl_get_error_code(), intl_get_error_message());
var_dump(intl_is_failure(U_ZERO_ERROR), intl_is_failure(U_ILLEGAL_ARGUMENT_ERROR), intl_is_failure(U_USING_DEFAULT_WARNING));
foreach ([0, 1, 5, 10, 15, -128, 65536, -5, 99999] as $code) {
    var_dump(intl_error_name($code));
}
var_dump(ini_get('intl.default_locale'), ini_get('intl.error_level'), ini_get('intl.use_exceptions'));
var_dump(ini_set('intl.default_locale', ''));
Locale::setDefault('de_DE');
var_dump(Locale::getDefault(), locale_get_default(), ini_get('intl.default_locale'));
var_dump(locale_set_default('fr_CA'), Locale::getDefault());
try {
    Locale::setDefault("a\0b");
} catch (ValueError $e) {
    echo $e->getMessage(), "\n";
}
var_dump(INTL_MAX_LOCALE_LEN, Normalizer::FORM_KC_CF, Normalizer::NFD, U_ERROR_LIMIT, IDNA_DEFAULT);

$samples = ["e\u{301}", "\u{e9}", "\u{fb01}", "\u{1e9b}\u{323}", "Ångström", "ＡＢＣ", "\u{2126}", "abc", "", "Straße", "\u{1100}\u{1161}\u{11a8}"];
$forms = [Normalizer::FORM_C, Normalizer::FORM_D, Normalizer::FORM_KC, Normalizer::FORM_KD, Normalizer::FORM_KC_CF];
foreach ($samples as $sample) {
    foreach ($forms as $form) {
        $normalized = Normalizer::normalize($sample, $form);
        echo bin2hex($sample), ' ', $form, ' ', bin2hex($normalized), ' ';
        var_dump(Normalizer::isNormalized($sample, $form), normalizer_is_normalized($normalized, $form));
    }
}
var_dump(normalizer_normalize("e\u{301}"));

var_dump(Normalizer::normalize("\xff"), intl_get_error_code(), intl_get_error_message());
var_dump(Normalizer::isNormalized("\xc3"), intl_get_error_message());
var_dump(Normalizer::normalize("ok"), intl_get_error_code(), intl_get_error_message());
foreach ([[Normalizer::class, 'normalize'], [Normalizer::class, 'isNormalized'], 'normalizer_normalize'] as $callable) {
    try {
        $callable('a', 5);
    } catch (ValueError $e) {
        echo $e->getMessage(), "\n";
    }
}

foreach (["\u{e9}", "\u{1e9b}", "\u{fb01}", "a", "", "ab", "\xff", "\xe2\x82", "\u{ac00}", "\u{1d15f}"] as $sample) {
    var_dump(Normalizer::getRawDecomposition($sample), intl_get_error_message());
    var_dump(normalizer_get_raw_decomposition($sample, Normalizer::FORM_KC));
}
var_dump(Normalizer::getRawDecomposition("\u{e9}", 99), intl_get_error_code());

// Errors as warnings and as exceptions.
ini_set('intl.error_level', E_WARNING);
var_dump(Normalizer::normalize("\xff"));
ini_set('intl.error_level', 0);
ini_set('intl.use_exceptions', 1);
try {
    var_dump(normalizer_normalize("\xff"));
} catch (IntlException $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
var_dump(intl_get_error_message());
ini_set('intl.use_exceptions', 0);
var_dump(ini_set('intl.error_level', '1x'));
var_dump(new IntlException('x') instanceof Exception);
