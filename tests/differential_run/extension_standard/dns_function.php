<?php
// dns_get_record(), dns_check_record()/checkdnsrr() and
// dns_get_mx()/getmxrr(). Nothing here depends on the network: argument
// errors, constants, a type mask that queries nothing, and lookups of
// `.invalid` names (RFC 6761: never resolve) and `localhost`, which
// both engines make through the same resolver and print without the
// TTL, so that they agree online and offline alike.

function show_call(string $callLabel, callable $testCallback): void
{
    try {
        $callResult = $testCallback();
        echo $callLabel, ': ', var_export($callResult, true), "\n";
    } catch (Throwable $thrownError) {
        echo $callLabel, ': ', get_class($thrownError), ': ', $thrownError->getMessage(), "\n";
    }
}

foreach (['DNS_A', 'DNS_NS', 'DNS_CNAME', 'DNS_SOA', 'DNS_PTR', 'DNS_HINFO', 'DNS_CAA', 'DNS_MX',
    'DNS_TXT', 'DNS_SRV', 'DNS_NAPTR', 'DNS_AAAA', 'DNS_A6', 'DNS_ANY', 'DNS_ALL'] as $constantName) {
    echo $constantName, ' = ', constant($constantName), "\n";
}
foreach (['dns_get_record', 'dns_check_record', 'checkdnsrr', 'dns_get_mx', 'getmxrr'] as $functionName) {
    $reflectedFunction = new ReflectionFunction($functionName);
    $parameterItems = [];
    foreach ($reflectedFunction->getParameters() as $reflectedParameter) {
        $parameterItems[] = ($reflectedParameter->isPassedByReference() ? '&' : '') . '$' . $reflectedParameter->getName()
            . ($reflectedParameter->isOptional() ? '?' : '');
    }
    echo $functionName, '(', implode(', ', $parameterItems), '): ', $reflectedFunction->getReturnType(), "\n";
}

// Argument errors.
show_call('check empty', fn() => dns_check_record(''));
show_call('checkdnsrr empty', fn() => checkdnsrr(''));
show_call('check bad type', fn() => dns_check_record('example.invalid', 'HINFO'));
show_call('checkdnsrr bad type', fn() => checkdnsrr('example.invalid', ''));
show_call('check null byte', fn() => dns_check_record("a\0b"));
show_call('check array', fn() => dns_check_record([]));
show_call('get null byte', fn() => dns_get_record("a\0b"));
show_call('get bad mask', fn() => dns_get_record('example.invalid', 15263480));
show_call('get negative mask', fn() => dns_get_record('example.invalid', -1));
show_call('get raw zero', fn() => dns_get_record('example.invalid', 0, raw: true));
show_call('get raw too big', fn() => dns_get_record('example.invalid', 65536, raw: true));
show_call('get string type', fn() => dns_get_record('example.invalid', 'A'));
show_call('get no arguments', fn() => dns_get_record());
show_call('mx null byte', fn() => dns_get_mx("a\0b", $hostItems));
show_call('getmxrr one argument', fn() => getmxrr('example.invalid'));

// The by-reference arrays are reset before the type is checked.
$authorityItems = 'kept?';
$additionalItems = 42;
try {
    dns_get_record('example.invalid', 15263480, $authorityItems, $additionalItems);
} catch (ValueError $thrownError) {
    echo $thrownError->getMessage(), "\n";
}
var_dump($authorityItems, $additionalItems);

// A mask with no type queries nothing.
$authorityItems = 'kept?';
var_dump(dns_get_record('example.invalid', 0, $authorityItems), $authorityItems);

// Names that never resolve.
show_call('get invalid', fn() => dns_get_record('nothing-here.invalid', DNS_A));
show_call('get invalid mx', fn() => dns_get_record('nothing-here.invalid', DNS_MX | DNS_TXT));
show_call('check invalid', fn() => dns_check_record('nothing-here.invalid'));
show_call('checkdnsrr invalid', fn() => checkdnsrr('nothing-here.invalid', 'a'));
$hostItems = 'kept?';
$weightItems = 'kept?';
var_dump(getmxrr('nothing-here.invalid', $hostItems, $weightItems), $hostItems, $weightItems);
$hostItems = 'kept?';
var_dump(dns_get_mx('nothing-here.invalid', $hostItems), $hostItems);

// localhost, without the TTL.
$recordItems = dns_get_record('localhost', DNS_A);
if (is_array($recordItems)) {
    foreach ($recordItems as &$recordItem) {
        unset($recordItem['ttl']);
    }
    unset($recordItem);
}
var_dump($recordItems);
var_dump(checkdnsrr('localhost', 'A') === (is_array($recordItems) && $recordItems !== []));
