<?php
var_dump(1 == 1.0, "1" == "01", "10" == "1e1", 100 == "1e2", "abc" == 0, null == false);
var_dump(1 === 1.0, "1" === "1", null === null, 0 == "", "0" == false, "" == null);
var_dump(1 <=> 2, 2 <=> 1, "a" <=> "a", "abc" <=> "abd", 1 <=> "a", null <=> -1);
var_dump(1 < 2, 2 > 1, 2 >= 2, 3 <= 2, "Z" < "a", INF > PHP_INT_MAX, NAN == NAN, NAN < 1, NAN > 1);
var_dump(1 != 2, 1 <> 1, 1 !== "1");
