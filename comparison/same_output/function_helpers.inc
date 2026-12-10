<?php
// Included by functions.php: its functions exist from the moment the include runs,
// and can be called above their declaration here.
echo 'helpers: ', format_price(5), "\n";
function format_price($price_value) {
    return '$' . scale_price($price_value, 1.5);
}
function scale_price($price_value, $scale_factor) {
    return $price_value * $scale_factor;
}
