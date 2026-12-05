<?php
// Floats printed with the shortest round-trip digits (var_dump, var_export,
// json_encode, serialize) and with `precision` digits (echo): exact ties
// round half to even, as php-src's zend_dtoa() does.
$sampleValues = [
    -519.03131103515625, 0.125, 0.375, 2.5, 1.5, 0.5, 1e23, 5e-324,
    1.7976931348623157e308, 2.2250738585072014e-308, 9007199254740993.0,
    0.1, 0.2, 0.3, 1 / 3, 2 / 3, 123456.789, 1e15, 1e16, 1e17, 1e-4, 1e-5,
];
// Dyadic fractions with few bits are exact in decimal: many ties.
for ($numeratorValue = 1; $numeratorValue < 400; $numeratorValue += 7) {
    for ($shiftValue = 1; $shiftValue <= 40; $shiftValue += 3) {
        $sampleValues[] = $numeratorValue / (1 << $shiftValue) + intdiv($numeratorValue, 3) * 1000;
        $sampleValues[] = -$numeratorValue * (2 ** 30) / (1 << $shiftValue);
    }
}
mt_srand(7);
for ($sampleIndex = 0; $sampleIndex < 2000; $sampleIndex++) {
    $sampleValues[] = unpack('E', pack('J', mt_rand() << 32 | mt_rand()))[1];
    $sampleValues[] = mt_rand(-100000, 100000) / (1 << mt_rand(0, 24));
}
foreach ($sampleValues as $sampleValue) {
    if (is_nan($sampleValue)) {
        continue;
    }
    echo var_export($sampleValue, true), ' ', json_encode($sampleValue), ' ', $sampleValue, "\n";
}
foreach ([1, 2, 3, 5, 10, 15, 17, 20] as $precisionValue) {
    ini_set('precision', $precisionValue);
    foreach (array_slice($sampleValues, 0, 400) as $sampleValue) {
        echo $sampleValue, ' ';
    }
    echo "\n";
}

// Precisions past a double's exact expansion (767 digits) print it whole.
foreach ([17, 40, 100, 1100000000] as $precision) {
    ini_set('precision', $precision);
    echo -1 * (2 ** -10), " ", 0.1, " ", 1 / 3, " ", 1e300, " ", -5e-324, "\n";
}
