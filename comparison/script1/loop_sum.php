<?php
$sum = 0;
for ($i = 0; $i < 50000000; $i++) {
    $sum = $sum + rand(1, 10);
}
echo $sum;
