<?php
// IntlDateFormatter with fixed time zones and explicit patterns, so the
// output doesn't depend on the ICU/CLDR version.
date_default_timezone_set('UTC');

$formatter = new IntlDateFormatter('en_US', IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'UTC', IntlDateFormatter::GREGORIAN, 'yyyy-MM-dd HH:mm:ss');
var_dump($formatter->format(0));
var_dump($formatter->format(86400 * 365 + 3661));
var_dump($formatter->format(1.5e9));
var_dump($formatter->format('1000000000'));
var_dump($formatter->format(new DateTime('2020-02-29 13:14:15', new DateTimeZone('UTC'))));
var_dump($formatter->format(['tm_year' => 120, 'tm_mon' => 1, 'tm_mday' => 29, 'tm_hour' => 1, 'tm_min' => 2, 'tm_sec' => 3]));
var_dump($formatter->format([]));
var_dump($formatter->format(['tm_year' => 'x']), $formatter->getErrorCode(), $formatter->getErrorMessage());
var_dump($formatter->format('abc'), intl_get_error_message());
var_dump($formatter->format(new stdClass()), intl_get_error_message());
var_dump($formatter->format(true), intl_get_error_message());

var_dump($formatter->getPattern(), $formatter->getDateType(), $formatter->getTimeType());
// getLocale() is left out: what ICU reports as the actual locale of a
// pattern-only formatter ("root" or "") changes between ICU versions.
var_dump($formatter->getCalendar(), $formatter->getTimeZoneId());
var_dump($formatter->isLenient());
$formatter->setLenient(false);
var_dump($formatter->isLenient());

var_dump($formatter->parse('2001-09-09 01:46:40'));
$offset = 3;
var_dump($formatter->parse('xx 2001-09-09 01:46:40 yy', $offset), $offset);
var_dump($formatter->parse('nope'), $formatter->getErrorCode(), $formatter->getErrorMessage());
var_dump($formatter->localtime('2020-02-29 13:14:15'));
$offset = 100;
var_dump($formatter->parse('2020', $offset));

var_dump($formatter->setPattern("dd.MM.yyyy 'um' HH:mm"));
var_dump($formatter->getPattern(), $formatter->format(1000000000));

var_dump($formatter->setTimeZone('Europe/Berlin'), $formatter->getTimeZoneId(), $formatter->format(1000000000));
var_dump($formatter->setTimeZone(new DateTimeZone('+05:30')), $formatter->getTimeZoneId(), $formatter->format(1000000000));
var_dump($formatter->setTimeZone(new DateTimeZone('America/New_York')), $formatter->getTimeZoneId());
try {
    $formatter->setTimeZone('Not/AZone');
} catch (IntlException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
var_dump($formatter->setTimeZone(null), $formatter->getTimeZoneId());

var_dump($formatter->setCalendar(IntlDateFormatter::TRADITIONAL), $formatter->getCalendar());
var_dump($formatter->setCalendar(5), $formatter->getErrorMessage());

$procedural = datefmt_create('de_DE', IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'Asia/Tokyo', null, 'yyyy/MM/dd HH:mm');
var_dump(datefmt_format($procedural, 0), datefmt_get_timezone_id($procedural), datefmt_get_pattern($procedural));
var_dump(datefmt_parse($procedural, '1970/01/01 09:00'));
var_dump(datefmt_get_error_code($procedural), datefmt_get_error_message($procedural));

var_dump(datefmt_create('en_US', 99, 0), intl_get_error_code(), intl_get_error_message());
var_dump(datefmt_create('en_US', 0, 99), intl_get_error_message());
var_dump(datefmt_create('en_US', IntlDateFormatter::PATTERN, 0), intl_get_error_message());
try {
    new IntlDateFormatter('en_US', 99, 0);
} catch (IntlException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    new IntlDateFormatter('en_US', 0, 0, 'UTC', 7);
} catch (IntlException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    datefmt_create('en_US', 0, 0, 'Bogus/Zone');
} catch (IntlException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    datefmt_create('xx', 0, 0);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

$unconstructed = (new ReflectionClass('IntlDateFormatter'))->newInstanceWithoutConstructor();
try {
    $unconstructed->format(0);
} catch (Error $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

$copy = clone $formatter;
var_dump($copy->getPattern() === $formatter->getPattern());

$date = new DateTime('2021-06-15 08:30:00', new DateTimeZone('Europe/Paris'));
var_dump(IntlDateFormatter::formatObject($date, 'yyyy-MM-dd HH:mm zzzz', 'en_US') !== false);
var_dump(IntlDateFormatter::formatObject($date, "yyyy-MM-dd'T'HH:mm:ss", 'en_US'));
var_dump(datefmt_format_object(new DateTimeImmutable('@86400'), 'yyyy-MM-dd HH:mm', 'en'));
var_dump(IntlDateFormatter::formatObject($date, [1, 2, 3]), intl_get_error_message());
var_dump(IntlDateFormatter::formatObject($date, [9, 0]), intl_get_error_message());
var_dump(IntlDateFormatter::formatObject($date, [0, 9]), intl_get_error_message());
var_dump(IntlDateFormatter::formatObject($date, 77), intl_get_error_message());
var_dump(IntlDateFormatter::formatObject($date, ''), intl_get_error_message());
var_dump(IntlDateFormatter::formatObject(new stdClass(), 'yyyy'), intl_get_error_message());
