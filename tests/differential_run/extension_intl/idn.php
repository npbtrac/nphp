<?php
// UTS #46 conversions of stable names.
var_dump(idn_to_ascii('bücher.example'));
var_dump(idn_to_ascii('ÄÖÜ.de'));
var_dump(idn_to_utf8('xn--bcher-kva.example'));
var_dump(idn_to_ascii('example.com'));
var_dump(idn_to_ascii('faß.de'), idn_to_ascii('faß.de', IDNA_DEFAULT & ~IDNA_NONTRANSITIONAL_TO_ASCII));
var_dump(idn_to_ascii('bücher.example', IDNA_DEFAULT, INTL_IDNA_VARIANT_UTS46, $info), $info);
var_dump(idn_to_ascii('-bad-.example', IDNA_USE_STD3_RULES, INTL_IDNA_VARIANT_UTS46, $info), $info);
var_dump(idn_to_utf8('xn--zz.example', IDNA_DEFAULT, INTL_IDNA_VARIANT_UTS46, $info), $info);
var_dump(idn_to_ascii(str_repeat('a', 300) . '.com'), intl_get_error_code());
var_dump(idn_to_ascii("bad\xff.com"), intl_get_error_code());
try {
    idn_to_ascii('');
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    idn_to_utf8('example.com', IDNA_DEFAULT, 0);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
