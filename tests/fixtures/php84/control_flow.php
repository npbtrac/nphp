<?php

declare(strict_types=1);

function classify(int $n): string
{
    if ($n < 0) {
        return 'negative';
    } elseif ($n === 0) {
        return 'zero';
    } else if ($n < 10) {
        return 'small';
    } else {
        return 'large';
    }
}

foreach ([-5, 0, 7, 42] as $n) {
    echo $n, ' is ', classify($n), "\n";
}

for ($i = 0, $j = 10; $i < $j; $i += 3, $j--) {
    if ($i === 3) {
        continue;
    }
    echo "i=$i j=$j\n";
}

$k = 0;
while (true) {
    if (++$k > 3) {
        break;
    }
}
do {
    $k--;
} while ($k > 0);
echo "k=$k\n";

foreach (['a' => 1, 'b' => 2] as $key => $value) {
    echo "$key => $value\n";
}

foreach ([[1, 2], [3, 4]] as [$first, $second]) {
    echo $first + $second, "\n";
}

switch ($k) {
    case 0:
        echo "switch: zero\n";
        break;
    case 1:
    default:
        echo "switch: other\n";
}

echo match (true) {
    $k > 0 => 'positive',
    $k === 0, $k === -0 => 'zero via match',
    default => 'negative',
}, "\n";

// Alternative syntax.
if ($k === 0):
    echo "alt if\n";
endif;
for ($i = 0; $i < 2; $i++):
    echo "alt for $i\n";
endfor;
foreach ([1] as $v):
    echo "alt foreach $v\n";
endforeach;
while ($k < 1):
    $k++;
endwhile;
switch ($k):
    case 1:
        echo "alt switch\n";
endswitch;

// Exceptions.
try {
    throw new InvalidArgumentException('bad');
} catch (LogicException | RuntimeException $e) {
    echo get_class($e), ': ', $e->getMessage(), "\n";
} finally {
    echo "finally\n";
}

// goto.
$n = 0;
loop:
$n++;
if ($n < 3) {
    goto loop;
}
echo "goto done $n\n";

list($p, , $q) = [1, 2, 3];
['x' => $x] = ['x' => 'keyed'];
echo "$p $q $x\n";

$data = ['set' => 1];
var_dump(isset($data['set']), empty($data['unset']));
unset($data['set']);
var_dump($data);
