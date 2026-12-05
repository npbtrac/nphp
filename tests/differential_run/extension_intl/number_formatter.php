<?php
// NumberFormatter and the numfmt_*() functions, with en_US and de_DE data
// that doesn't change between CLDR releases.
$decimal = new NumberFormatter('en_US', NumberFormatter::DECIMAL);
foreach ([1234567.891, 0, -42, 1.5, PHP_INT_MAX, 0.1 + 0.2, -0.0, 1e20, INF, -INF] as $number) {
    var_dump($decimal->format($number));
}
var_dump($decimal->format(1234.5, NumberFormatter::TYPE_INT32), $decimal->format(3000000000, NumberFormatter::TYPE_INT32));
var_dump($decimal->format(12.75, NumberFormatter::TYPE_INT64), $decimal->format(12, NumberFormatter::TYPE_DOUBLE));
foreach ([[$decimal, 'format'], 'numfmt_format'] as $callable) {
    foreach ([4, 99] as $type) {
        try {
            is_array($callable) ? $callable(1, $type) : $callable($decimal, 1, $type);
        } catch (ValueError $e) {
            echo $e->getMessage(), "\n";
        }
    }
}
var_dump(numfmt_format($decimal, 98765.4321));
$german = numfmt_create('de_DE', NumberFormatter::DECIMAL);
var_dump($german->format(1234567.891), $german->getLocale(), $german->getSymbol(NumberFormatter::DECIMAL_SEPARATOR_SYMBOL));
$percent = new NumberFormatter('en_US', NumberFormatter::PERCENT);
var_dump($percent->format(0.256), $percent->getPattern());
$scientific = new NumberFormatter('en_US', NumberFormatter::SCIENTIFIC);
var_dump($scientific->format(1234567.891));
$currency = new NumberFormatter('en_US', NumberFormatter::CURRENCY);
var_dump($currency->formatCurrency(1234.5, 'USD'), numfmt_format_currency($currency, -3.456, 'USD'));
var_dump($currency->parseCurrency('$1,234.50', $code), $code);
$position = 1;
var_dump($currency->parseCurrency('x$9.99 left', $code2, $position), $code2, $position);
var_dump($currency->parseCurrency('nothing', $code3), $code3, $currency->getErrorCode(), $currency->getErrorMessage());

// Parsing.
var_dump($decimal->parse('1,234.5'), $decimal->parse('1,234.5', NumberFormatter::TYPE_INT32), $decimal->parse('-77', NumberFormatter::TYPE_INT64));
$offset = 2;
var_dump($decimal->parse('ab123.5cd', NumberFormatter::TYPE_DOUBLE, $offset), $offset);
$offset = 0;
var_dump(numfmt_parse($decimal, 'é12', NumberFormatter::TYPE_DOUBLE, $offset), $offset, intl_get_error_message());
$offset = 1;
var_dump($decimal->parse("\u{e9}12", NumberFormatter::TYPE_DOUBLE, $offset), $offset, intl_get_error_message());
var_dump($decimal->parse('abc'), $decimal->getErrorCode(), $decimal->getErrorMessage(), intl_get_error_code());
var_dump($decimal->parse("\xff"), $decimal->getErrorMessage());
try {
    $decimal->parse('1', NumberFormatter::TYPE_CURRENCY);
} catch (ValueError $e) {
    echo $e->getMessage(), "\n";
}

// Attributes, text attributes, symbols and patterns.
$formatter = new NumberFormatter('en_US', NumberFormatter::DECIMAL);
foreach ([NumberFormatter::GROUPING_USED, NumberFormatter::MAX_FRACTION_DIGITS, NumberFormatter::MIN_INTEGER_DIGITS, NumberFormatter::GROUPING_SIZE, NumberFormatter::ROUNDING_MODE, NumberFormatter::ROUNDING_INCREMENT, NumberFormatter::LENIENT_PARSE, 99] as $attribute) {
    var_dump($formatter->getAttribute($attribute));
}
var_dump($formatter->getErrorMessage());
var_dump($formatter->setAttribute(NumberFormatter::MAX_FRACTION_DIGITS, 1), $formatter->format(3.14159));
var_dump($formatter->setAttribute(NumberFormatter::MIN_FRACTION_DIGITS, 4.9), $formatter->format(3.1));
var_dump($formatter->setAttribute(NumberFormatter::ROUNDING_INCREMENT, 0.5), $formatter->format(3.3), $formatter->getAttribute(NumberFormatter::ROUNDING_INCREMENT));
var_dump($formatter->setAttribute(99, 1), $formatter->getErrorCode(), $formatter->getErrorMessage());
var_dump($formatter->getTextAttribute(NumberFormatter::NEGATIVE_PREFIX), $formatter->setTextAttribute(NumberFormatter::NEGATIVE_PREFIX, 'minus '), $formatter->format(-5));
var_dump($formatter->setTextAttribute(NumberFormatter::POSITIVE_SUFFIX, "\xff"), $formatter->getErrorMessage());
var_dump($formatter->getTextAttribute(NumberFormatter::DEFAULT_RULESET), $formatter->getErrorMessage());
var_dump($formatter->getSymbol(NumberFormatter::GROUPING_SEPARATOR_SYMBOL), $formatter->setSymbol(NumberFormatter::GROUPING_SEPARATOR_SYMBOL, '_'));
var_dump((new NumberFormatter('en_US', NumberFormatter::DECIMAL))->format(1234567));
var_dump($formatter->getSymbol(-1), intl_get_error_message(), $formatter->setSymbol(100, 'x'), intl_get_error_message());
var_dump($formatter->setPattern('#,##0.00;(#)'), $formatter->getPattern(), $formatter->format(-1234.5));
var_dump($formatter->setPattern("0.0'"), $formatter->getErrorMessage(), intl_get_error_code());
var_dump(numfmt_get_pattern($formatter), $formatter->getLocale(Locale::VALID_LOCALE), $formatter->getLocale(5), $formatter->getErrorMessage());

$patterned = new NumberFormatter('en_US', NumberFormatter::PATTERN_DECIMAL, '000.##');
var_dump($patterned->format(5.678), $patterned->getPattern());
$cloned = clone $patterned;
$cloned->setPattern('0.0');
var_dump($patterned->format(5.678), $cloned->format(5.678));

// Creation errors.
var_dump(numfmt_create('en_US', 9999), intl_get_error_code(), intl_get_error_message());
var_dump(numfmt_create(str_repeat('x', 200), NumberFormatter::DECIMAL), intl_get_error_message());
var_dump(NumberFormatter::create('en_US', NumberFormatter::PATTERN_DECIMAL, "0'"), intl_get_error_message());
foreach (['numfmt_create', fn ($l, $s) => new NumberFormatter($l, $s)] as $factory) {
    try {
        var_dump($factory('xx_invalid_locale_123', NumberFormatter::DECIMAL));
    } catch (ValueError $e) {
        echo get_class($e), ': ', $e->getMessage(), "\n";
    }
}
try {
    new NumberFormatter('en_US', 9999);
} catch (IntlException $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
try {
    new NumberFormatter(str_repeat('x', 200), 1);
} catch (IntlException $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
try {
    $decimal->__construct('en_US', 1);
} catch (Error $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
class LazyFormatter extends NumberFormatter
{
    public function __construct()
    {
    }
}
$lazy = new LazyFormatter();
try {
    $lazy->format(1);
} catch (Error $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
try {
    clone $lazy;
} catch (Error $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
}
var_dump($lazy->getErrorCode());

// A passed null offset counts as 0.
$nullOffset = null;
$offsetFormatter = new NumberFormatter('en_US', NumberFormatter::DECIMAL);
var_dump($offsetFormatter->parse('123 rest', NumberFormatter::TYPE_DOUBLE, $nullOffset), $nullOffset);
