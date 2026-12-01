<?php

// Integer literals in every base, with digit separators.
$dec = 1_000_000;
$hex = 0xFF;
$oct = 0o17;
$legacyOct = 017;
$bin = 0b1010;
echo $dec, ' ', $hex, ' ', $oct, ' ', $legacyOct, ' ', $bin, "\n";

// Float literals.
$floats = [1.5, .5, 1., 1e3, 2.5E-3, 1_000.000_1];
echo implode(' ', $floats), "\n";

# Arithmetic and assignment operators.
$a = 7;
$b = 3;
$a += 1; $a -= 1; $a *= 2; $a /= 2; $a %= 5; $a **= 2;
echo $a + $b - $b * $b / $b % 2 ** 3, "\n";

/* Bitwise operators. */
$bits = 0b1100;
$bits <<= 1; $bits >>= 1; $bits &= 0b1010; $bits |= 1; $bits ^= 2;
echo $bits << 2, ' ', $bits >> 1, ' ', ~$bits & 0xF, ' ', $bits | 16, ' ', $bits ^ 1, "\n";

// Comparison, logical and null-coalescing operators.
$x = null;
$x ??= 'default';
var_dump(
    1 == 1.0, 1 === 1, 1 != 2, 1 <> 2, 1 !== '1',
    1 < 2, 2 > 1, 1 <= 1, 2 >= 3, 1 <=> 2,
    true && !false, false || true, true and false, true or false, true xor true,
    $x ?? 'unused', $x ? 'yes' : 'no', $x ?: 'empty',
);

// Increment, decrement, string concatenation.
$i = 0;
$i++; ++$i; $i--; --$i;
$s = 'a';
$s .= 'b' . 'c';
echo $i, ' ', $s, "\n";

// Casts, including spacing and case variations.
var_dump((int) '42abc', ( float )'1.5', (string) 3, (bool) 0, (array) 'x', (object) ['k' => 1], (INT) 7.9);

// Error suppression and references.
$arr = [1, 2, 3];
$ref = &$arr[0];
$ref = 10;
echo @$arr[99] ?? 'missing', ' ', $arr[0], "\n";
