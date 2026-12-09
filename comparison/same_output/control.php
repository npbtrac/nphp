<?php
// if, elseif, else if, else, while, for, comments and echo with several values.
$n = 0; # a comment
while ($n < 12) { /* a comment
   over two lines */
    if ($n % 3 == 0) {
        echo 'f', $n;
    } elseif ($n % 3 == 1) {
        echo 'g';
    } else if ($n == 5) {
        echo 'five';
    } else {
        echo '-';
    }
    $n++;
}
echo "\n";
for ($i = 0; $i < 5 && $i != 3; $i++) { echo $i; } echo "\n";
for ($i = 10; $i > 0; $i = $i - 3) { echo $i, ','; } echo "\n";
$w = 3; while ($w--) { echo $w; } echo "\n";
$x = 0; while ($x < 100) { if ($x > 5 && $x % 2 == 1 || $x == 2) { echo $x, ' '; } $x++; } echo "\n";
if (1 < 2) { if ('a' == 'a') { echo 'nested'; } } echo "\n"; // end ?>
Text between tags <?php echo 'and back'; # to the tag ?>
<?php echo "end\n";
