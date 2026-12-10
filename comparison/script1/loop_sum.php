<?php
$sum = 0;
for ($i = 0; $i < 10000000; $i++) {
    $sum = $sum + rand(1, 10);
}
echo $sum;
