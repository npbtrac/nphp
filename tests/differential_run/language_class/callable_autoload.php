<?php
// Callables that name a class not loaded yet: the class is autoloaded
// (Symfony's VarDumper calls "Class::method" strings).
spl_autoload_register(function ($className) {
    echo "autoload $className\n";
    eval("class $className { public static function doubleValue(\$inputValue) { return \$inputValue * 2; } }");
});
$stringCallable = "FirstLoaded::doubleValue";
echo $stringCallable(2), "\n";
$arrayCallable = ["SecondLoaded", "doubleValue"];
echo $arrayCallable(3), "\n";
echo call_user_func("ThirdLoaded::doubleValue", 4), "\n";
echo call_user_func_array(["FourthLoaded", "doubleValue"], [5]), "\n";
var_dump(is_callable("FifthLoaded::doubleValue"));
echo json_encode(array_map("SixthLoaded::doubleValue", [6, 7])), "\n";
$firstClassCallable = Closure::fromCallable("SeventhLoaded::doubleValue");
echo $firstClassCallable(8), "\n";
var_dump(is_callable("MissingClass::doubleValue", false));
