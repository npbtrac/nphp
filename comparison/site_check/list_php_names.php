<?php

/*
 * Every name the PHP that runs this has, as
 * crates/nphp/src/php_name_catalogue.txt writes them, for
 * crates/nphp/tests/php_name_test.rs:
 *
 *     php -n list_php_names.php
 *
 * prints a line for each: its extension, its kind and the name, with a tab
 * between them.
 */

$nameMap = [];
foreach (get_loaded_extensions() as $extensionName) {
    $extensionReflection = new ReflectionExtension($extensionName);
    $shownName = $extensionReflection->getName();
    foreach ($extensionReflection->getFunctions() as $functionReflection) {
        $nameMap['functions'][$functionReflection->getName()] = $shownName;
    }
    foreach ($extensionReflection->getClassNames() as $className) {
        $nameMap['classes'][$className] = $shownName;
    }
    foreach ($extensionReflection->getConstants() as $constantName => $constantValue) {
        $nameMap['constants'][$constantName] = $shownName;
    }
    foreach ($extensionReflection->getINIEntries() as $settingName => $settingValue) {
        $nameMap['settings'][$settingName] = $shownName;
    }
}
foreach ($nameMap as $kindName => $kindNames) {
    foreach ($kindNames as $phpName => $shownName) {
        echo $shownName, "\t", $kindName, "\t", $phpName, "\n";
    }
}
