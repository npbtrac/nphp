<?php
// The date extension with fixed time zones and timestamps (never the
// current time), so real PHP and nphp print the same.
date_default_timezone_set('UTC');
var_dump(date_default_timezone_get());
$fixedTimestamp = 1700000000;
echo date("d D j l N S w z W F m M n t L o y Y a A B g G h H i s u v e I O P p T Z c r U", $fixedTimestamp), "\n";
echo gmdate(DATE_RFC2822, 86400 * 365), " ", gmdate("\\Y\\m\\d Y", 0), "\n";
echo date("jS", strtotime("2024-01-01")), date("jS", strtotime("2024-01-02")), date("jS", strtotime("2024-01-03")), date("jS", strtotime("2024-01-11")), date("jS", strtotime("2024-01-22")), "\n";
var_dump(idate("Y", $fixedTimestamp), idate("z", $fixedTimestamp), idate("xx"), idate("Q"));
var_dump(strtotime("2021-03-04 05:06:07"), strtotime("next monday", $fixedTimestamp), strtotime("last day of february 2024"), strtotime(""), strtotime("nonsense words here"));
var_dump(mktime(1, 2, 3, 4, 5, 2006), gmmktime(0, 0, 0, 1, 1, 70), mktime(0, 0, 0, 2, 30, 2023));
var_dump(checkdate(2, 29, 2001), checkdate(2, 29, 2004), checkdate(13, 1, 2004), checkdate(1, 1, 0));
print_r(getdate($fixedTimestamp));
print_r(localtime($fixedTimestamp, true));
print_r(localtime($fixedTimestamp));

foreach (['Europe/Paris', 'America/New_York', 'Asia/Tokyo'] as $zoneName) {
    date_default_timezone_set($zoneName);
    echo $zoneName, ": ", date("Y-m-d H:i:s T P I", $fixedTimestamp), " ", date("c", 1719835200), " ", mktime(12, 0, 0, 7, 1, 2024), "\n";
}
date_default_timezone_set('UTC');
var_dump(date_default_timezone_set('Not/AZone'));

print_r(date_parse("2006-12-12 10:00:00.5 +1 week +1 hour"));
print_r(date_parse("Feb 30 2010 25:61 Europe/Paris"));
print_r(date_parse_from_format("j.n.Y H:iP", "6.1.2009 13:00+01:00"));
print_r(date_parse_from_format("Y-m-d", "2009-02-30 extra"));

$paris = new DateTimeZone("Europe/Paris");
$dateTime = new DateTime("2020-02-29 13:14:15.123456", $paris);
var_dump($dateTime);
echo $dateTime->format(DATE_ATOM), " ", $dateTime->format("u v e T U"), "\n";
$dateTime->modify("+1 month");
echo $dateTime->format("Y-m-d H:i:s T"), "\n";
$dateTime->setDate(2021, 13, 35)->setTime(25, 70, 80, 5);
echo $dateTime->format("Y-m-d H:i:s.u"), "\n";
$dateTime->setISODate(2024, 1, 1);
echo $dateTime->format("Y-m-d l W o"), "\n";
$dateTime->setTimestamp(0);
echo $dateTime->format("c"), " ", $dateTime->getTimestamp(), " ", $dateTime->getOffset(), "\n";
$dateTime->setTimezone(new DateTimeZone("+05:30"));
var_dump($dateTime);
$dateTime->setTimezone(new DateTimeZone("EST"));
var_dump($dateTime, $dateTime->getTimezone());
var_dump(date_modify(new DateTime("2020-01-01"), "garbage"));
var_dump(date_create("bogus"), DateTime::getLastErrors());
var_dump(timezone_open("Mars/Olympus"));

$immutable = new DateTimeImmutable("2024-06-01 12:00", new DateTimeZone("America/New_York"));
$tokyoTime = $immutable->setTimezone(new DateTimeZone("Asia/Tokyo"));
echo $immutable->format("c"), " ", $tokyoTime->format("c"), "\n";
$oneSecond = new DateInterval("PT1S");
$laterTime = $immutable->add($oneSecond);
$utcTime = new DateTime("2024-06-01 16:00", new DateTimeZone("UTC"));
var_dump($immutable == $tokyoTime, $immutable < $tokyoTime, $laterTime > $tokyoTime, $utcTime == $immutable);
$serializedText = serialize($immutable);
echo $serializedText, "\n";
var_dump(unserialize($serializedText));
var_export($immutable);
echo "\n", json_encode($immutable), "\n";
var_dump(DateTime::createFromImmutable($immutable), DateTimeImmutable::createFromMutable(new DateTime("@86400")));
var_dump(DateTime::createFromFormat("Y-m-d H:i:s", "2021-02-03 04:05:06", new DateTimeZone("Asia/Tokyo")));
var_dump(DateTimeImmutable::createFromFormat("!d/m/Y", "15/08/2023"), DateTime::createFromFormat("Y-m-d", "nope"));
var_dump(DateTime::createFromTimestamp(1234567890.5), DateTimeImmutable::createFromTimestamp(-1));
var_dump($immutable->setMicrosecond(42)->getMicrosecond());

$diffInterval = (new DateTime("2000-01-01"))->diff(new DateTime("2024-03-15 10:00"));
var_dump($diffInterval);
echo $diffInterval->format("%y years %m months %d days %a total %R %H:%I:%S %%"), "\n";
$isoInterval = new DateInterval("P1Y2M3DT4H5M6S");
var_dump($isoInterval);
echo (new DateTime("2024-01-31"))->add(new DateInterval("P1M"))->format("Y-m-d"), " ", (new DateTime("2024-03-31"))->sub(new DateInterval("P1M"))->format("Y-m-d"), "\n";
$stringInterval = DateInterval::createFromDateString("3 days ago");
var_dump($stringInterval, $stringInterval->d);
var_dump(date_interval_create_from_date_string("2024-01-01"));
var_dump(unserialize(serialize($isoInterval)));

$period = new DatePeriod(new DateTimeImmutable("2024-01-01"), new DateInterval("P1W"), 3);
foreach ($period as $periodKey => $periodDate) {
    echo $periodKey, " ", get_class($periodDate), " ", $periodDate->format("Y-m-d l"), "\n";
}
$endPeriod = new DatePeriod(new DateTime("2024-01-30"), new DateInterval("P1M"), new DateTime("2024-06-01"), DatePeriod::EXCLUDE_START_DATE);
foreach ($endPeriod as $periodDate) {
    echo $periodDate->format("Y-m-d"), "\n";
}
var_dump($endPeriod->getStartDate(), $endPeriod->getEndDate(), $endPeriod->getRecurrences(), $period->getRecurrences(), $period->recurrences);
foreach (DatePeriod::createFromISO8601String("R2/2012-07-01T00:00:00Z/P7D") as $periodDate) {
    echo $periodDate->format(DATE_RFC3339), "\n";
}

print_r((new DateTimeZone("Europe/Paris"))->getLocation());
print_r((new DateTimeZone("Europe/Paris"))->getTransitions(1700000000, 1750000000));
var_dump((new DateTimeZone("Europe/London"))->getOffset(new DateTime("2024-07-01")), timezone_name_from_abbr("CET"), timezone_name_from_abbr("", 3600, 0));
var_dump(count(DateTimeZone::listIdentifiers()) > 400, DateTimeZone::listIdentifiers(DateTimeZone::PER_COUNTRY, "NZ"), DateTimeZone::listIdentifiers(DateTimeZone::ANTARCTICA));
var_dump(new DateTimeZone("+0200"), new DateTimeZone("CEST"));
print_r(DateTimeZone::listAbbreviations()["cest"][0]);
print_r(date_sun_info(1700000000, 48.85, 2.35));

// Calls that throw come last: nphp keeps the object they were made on
// alive a little longer than PHP, which shows in later object ids.
try {
    (new DateTime("2020-01-01"))->modify("garbage");
} catch (DateMalformedStringException $exception) {
    echo get_class($exception), ": ", $exception->getMessage(), "\n";
}
try {
    new DateTime("not a date at all");
} catch (Exception $exception) {
    echo get_class($exception), ": ", $exception->getMessage(), "\n";
}
try {
    new DateTimeZone("Mars/Olympus");
} catch (Exception $exception) {
    echo get_class($exception), ": ", $exception->getMessage(), "\n";
}
try {
    new DateInterval("bogus");
} catch (Exception $exception) {
    echo get_class($exception), ": ", $exception->getMessage(), "\n";
}
