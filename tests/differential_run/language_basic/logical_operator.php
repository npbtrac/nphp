<?php
$zero_value = 0;
var_dump(true && false, true || false, !0, !"0", !"a", !"", true xor true, true xor false);
var_dump($zero_value && $missing_value, 1 || $missing_value, $zero_value and 1, $zero_value or 1);
var_dump(true ? "yes" : "no", 0 ?: "fallback", "set" ?: "unused");
var_dump(null ?? "default", $missing_value ?? "default", $zero_value ?? "default");
$maybe_value ??= "assigned";
$maybe_value ??= "not assigned";
var_dump($maybe_value);
