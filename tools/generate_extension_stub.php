<?php

/**
 * Writes the PHP stub of an extension: the declarations of its constants,
 * functions and classes, read from PHP 8.5's own reflection, so every
 * parameter name, type and default value is exactly PHP's.
 *
 *     tools/run_in_docker.sh php tools/generate_extension_stub.php standard \
 *         > crates/nphp_ext_standard/src/standard.stub.php
 *
 * Run it in the test environment image (tools/run_in_docker.sh), so the
 * declarations are the reference PHP's.
 *
 * nphp compiles the stub and gives each function or method that has a Rust
 * handler its handler (see crates/nphp_ext_api). A function without a
 * handler isn't declared, so `function_exists()` stays false until it is
 * written; a method without one stops with "not supported yet".
 *
 * Several extensions can be named (`spl reflection`), and `--skip-class`
 * leaves out classes the engine declares itself; `--only-class` writes only
 * the classes named (and no constant or function), for the engine's own
 * stub (tools/generate_engine_stub.sh). `--skip-constant` leaves out a
 * constant whose value depends on the build (iconv's `ICONV_IMPL`), which
 * the extension adds itself. `--skip-property Class::name` leaves out a
 * property the class's own handlers compute (ZipArchive's `numFiles`), and
 * `--constant-value Class::NAME value` gives a class constant the string
 * value of nphp's build (ZipArchive's `LIBZIP_VERSION`, the bundled
 * libzip's version).
 *
 * A method's tentative return type (PHP 8.1+, `Iterator::current(): mixed`)
 * is written with an `@tentative-return-type` doc comment before the
 * method, as in php-src's own stubs: a class overriding the method without
 * a compatible return type gets a deprecation, not an error.
 */

/** A type as a stub writes it: classes fully qualified. */
function renderTypeText(?ReflectionType $reflectionType): string
{
    if ($reflectionType === null) {
        return '';
    }
    if ($reflectionType instanceof ReflectionUnionType) {
        $partItems = [];
        foreach ($reflectionType->getTypes() as $partType) {
            $partText = renderTypeText($partType);
            $partItems[] = $partType instanceof ReflectionIntersectionType ? "($partText)" : $partText;
        }
        return implode('|', $partItems);
    }
    if ($reflectionType instanceof ReflectionIntersectionType) {
        return implode('&', array_map('renderTypeText', $reflectionType->getTypes()));
    }
    $typeName = $reflectionType->getName();
    $isBuiltin = $reflectionType->isBuiltin()
        || in_array(strtolower($typeName), ['self', 'static', 'parent'], true);
    $typeText = $isBuiltin ? $typeName : '\\' . $typeName;
    if ($reflectionType->allowsNull() && !in_array($typeName, ['mixed', 'null'], true)) {
        return '?' . $typeText;
    }
    return $typeText;
}

/** A value as PHP source: `-1`, `'text'`, `INF`, `[1, 2]`. */
function renderValueText(mixed $phpValue): string
{
    if (is_float($phpValue)) {
        // Without the INF and NAN constants, which a stub may be declaring.
        if (is_nan($phpValue)) {
            return '1.0E+1000 - 1.0E+1000';
        }
        if (is_infinite($phpValue)) {
            return $phpValue > 0 ? '1.0E+1000' : '-1.0E+1000';
        }
        $floatText = var_export($phpValue, true);
        return str_contains($floatText, '.') || str_contains($floatText, 'E') ? $floatText : $floatText . '.0';
    }
    if (is_array($phpValue)) {
        $elementItems = [];
        $isList = array_is_list($phpValue);
        foreach ($phpValue as $arrayKey => $elementValue) {
            $elementItems[] = ($isList ? '' : var_export($arrayKey, true) . ' => ') . renderValueText($elementValue);
        }
        return '[' . implode(', ', $elementItems) . ']';
    }
    if (is_string($phpValue)) {
        // Control bytes as escapes, so the stub stays readable text.
        if (preg_match('/[\x00-\x1f\x7f]/', $phpValue)) {
            return '"' . addcslashes($phpValue, "\0..\37\\\"\$\177") . '"';
        }
        return var_export($phpValue, true);
    }
    return var_export($phpValue, true);
}

/** A parameter: `int $flags = ENT_QUOTES`, `mixed &...$vars`. */
function renderParameterText(ReflectionParameter $reflectionParameter): string
{
    // A "prefer reference" parameter (`array_multisort()`) takes a
    // variable by reference and any other value by value.
    $parameterText = $reflectionParameter->isPassedByReference() && $reflectionParameter->canBePassedByValue()
        ? '#[\\PreferReference] '
        : '';
    if ($reflectionParameter->getAttributes('SensitiveParameter') !== []) {
        $parameterText .= '#[\\SensitiveParameter] ';
    }
    $typeText = renderTypeText($reflectionParameter->getType());
    if ($typeText !== '') {
        $parameterText .= $typeText . ' ';
    }
    if ($reflectionParameter->isPassedByReference()) {
        $parameterText .= '&';
    }
    if ($reflectionParameter->isVariadic()) {
        $parameterText .= '...';
    }
    $parameterText .= '$' . $reflectionParameter->getName();
    if ($reflectionParameter->isOptional() && !$reflectionParameter->isVariadic()) {
        // The default as PHP's own declaration writes it.
        if (preg_match('/ = (.*) \]$/s', (string) $reflectionParameter, $defaultMatch)
            && $defaultMatch[1] !== '<default>') {
            // Class names in the default are fully qualified, since the
            // stub declares them inside `namespace` blocks.
            $parameterText .= ' = ' . preg_replace_callback(
                '/(?<![\\\\\w$\'"])([A-Za-z_][\w\\\\]*)::/',
                fn (array $nameMatch): string => in_array(strtolower($nameMatch[1]), ['self', 'static', 'parent'], true)
                    ? $nameMatch[0]
                    : '\\' . $nameMatch[1] . '::',
                $defaultMatch[1]
            );
        } else {
            // Optional without a default PHP can show: the handler checks
            // whether it was passed.
            $parameterText .= ' = null';
        }
    }
    return $parameterText;
}

/** `#[\Deprecated(...)]` lines for a deprecated function or method. */
function renderAttributePrefix(ReflectionFunctionAbstract $reflectionFunction): string
{
    $prefixText = '';
    foreach ($reflectionFunction->getAttributes() as $functionAttribute) {
        $argumentItems = [];
        foreach ($functionAttribute->getArguments() as $argumentName => $argumentValue) {
            $argumentItems[] = (is_string($argumentName) ? "$argumentName: " : '') . renderValueText($argumentValue);
        }
        $prefixText .= '#[\\' . $functionAttribute->getName() . '(' . implode(', ', $argumentItems) . ')] ';
    }
    return $prefixText;
}

function renderSignatureText(ReflectionFunctionAbstract $reflectionFunction, bool $isMethod): string
{
    $parameterItems = array_map('renderParameterText', $reflectionFunction->getParameters());
    $signatureText = ($reflectionFunction->returnsReference() ? '&' : '')
        . $reflectionFunction->getName()
        . '(' . implode(', ', $parameterItems) . ')';
    $returnType = $isMethod && $reflectionFunction->hasTentativeReturnType()
        ? $reflectionFunction->getTentativeReturnType()
        : $reflectionFunction->getReturnType();
    if ($returnType !== null) {
        $signatureText .= ': ' . renderTypeText($returnType);
    }
    return $signatureText;
}

/**
 * The lines of one class, interface, trait or enum. `$skipPropertySet`
 * and `$constantValueMap` are keyed by `Class::name`.
 */
function renderClassLines(ReflectionClass $reflectionClass, array $skipPropertySet = [], array $constantValueMap = []): array
{
    $shortName = $reflectionClass->getShortName();
    $lineItems = [];
    if ($reflectionClass->getAttributes('Attribute') !== []) {
        $attributeFlag = $reflectionClass->getAttributes('Attribute')[0]->getArguments()[0] ?? Attribute::TARGET_ALL;
        $lineItems[] = "#[\\Attribute($attributeFlag)]";
    }
    $parentClass = $reflectionClass->getParentClass();
    $directInterfaceItems = collectDirectInterfaceItems($reflectionClass);
    if ($reflectionClass->isInterface()) {
        $headerText = "interface $shortName";
        if ($directInterfaceItems !== []) {
            $headerText .= ' extends ' . implode(', ', array_map(fn ($name) => "\\$name", $directInterfaceItems));
        }
    } elseif ($reflectionClass->isEnum()) {
        $enumInfo = new ReflectionEnum($reflectionClass->getName());
        $headerText = "enum $shortName";
        if ($enumInfo->isBacked()) {
            $headerText .= ': ' . $enumInfo->getBackingType();
        }
        $enumInterfaceItems = array_diff($directInterfaceItems, ['UnitEnum', 'BackedEnum']);
        if ($enumInterfaceItems !== []) {
            $headerText .= ' implements ' . implode(', ', array_map(fn ($name) => "\\$name", $enumInterfaceItems));
        }
    } elseif ($reflectionClass->isTrait()) {
        $headerText = "trait $shortName";
    } else {
        $headerText = '';
        if ($reflectionClass->isFinal()) {
            $headerText .= 'final ';
        }
        if ($reflectionClass->isAbstract()) {
            $headerText .= 'abstract ';
        }
        if ($reflectionClass->isReadOnly()) {
            $headerText .= 'readonly ';
        }
        $headerText .= "class $shortName";
        if ($parentClass !== false) {
            $headerText .= ' extends \\' . $parentClass->getName();
        }
        if ($directInterfaceItems !== []) {
            $headerText .= ' implements ' . implode(', ', array_map(fn ($name) => "\\$name", $directInterfaceItems));
        }
    }
    $lineItems[] = $headerText;
    $lineItems[] = '{';
    if ($reflectionClass->isEnum()) {
        foreach ((new ReflectionEnum($reflectionClass->getName()))->getCases() as $enumCase) {
            $caseText = '    case ' . $enumCase->getName();
            if ($enumCase instanceof ReflectionEnumBackedCase) {
                $caseText .= ' = ' . renderValueText($enumCase->getBackingValue());
            }
            $lineItems[] = $caseText . ';';
        }
    }
    foreach ($reflectionClass->getReflectionConstants() as $classConstant) {
        if ($classConstant->getDeclaringClass()->getName() !== $reflectionClass->getName()
            || $classConstant->isEnumCase()) {
            continue;
        }
        $constantText = '    ';
        // `#[\Deprecated]` and the other attributes of the constant.
        foreach ($classConstant->getAttributes() as $constantAttribute) {
            $argumentItems = [];
            foreach ($constantAttribute->getArguments() as $argumentName => $argumentValue) {
                $argumentItems[] = (is_string($argumentName) ? "$argumentName: " : '') . renderValueText($argumentValue);
            }
            $constantText .= '#[\\' . $constantAttribute->getName() . '(' . implode(', ', $argumentItems) . ')] ';
        }
        if ($classConstant->isFinal() && !$reflectionClass->isInterface()) {
            $constantText .= 'final ';
        }
        $constantText .= implode(' ', Reflection::getModifierNames($classConstant->getModifiers() & ~ReflectionClassConstant::IS_FINAL));
        // The type goes after `const`: `public const int NAME = 1;`.
        $constantText .= ' const';
        if ($classConstant->hasType()) {
            $constantText .= ' ' . renderTypeText($classConstant->getType());
        }
        $memberKey = $reflectionClass->getName() . '::' . $classConstant->getName();
        $constantValue = array_key_exists($memberKey, $constantValueMap)
            ? $constantValueMap[$memberKey]
            : $classConstant->getValue();
        $constantText .= ' ' . $classConstant->getName() . ' = ' . renderValueText($constantValue) . ';';
        $lineItems[] = $constantText;
    }
    foreach ($reflectionClass->getProperties() as $classProperty) {
        // An enum's `name` and `value` come with the enum itself.
        if ($classProperty->getDeclaringClass()->getName() !== $reflectionClass->getName()
            || $reflectionClass->isEnum()) {
            continue;
        }
        // A virtual property without hooks (DatePeriod's `start`, ...) has
        // no storage: the class's own property handlers compute it, as
        // the extension does in nphp. It can't be declared in PHP code.
        if ($classProperty->isVirtual() && !$classProperty->hasHooks()) {
            continue;
        }
        if (isset($skipPropertySet[$reflectionClass->getName() . '::' . $classProperty->getName()])) {
            continue;
        }
        $propertyText = '    ' . implode(' ', Reflection::getModifierNames($classProperty->getModifiers()));
        if ($classProperty->hasType()) {
            $propertyText .= ' ' . renderTypeText($classProperty->getType());
        }
        $propertyText .= ' $' . $classProperty->getName();
        if ($classProperty->hasDefaultValue() && !($classProperty->hasType() && $classProperty->getDefaultValue() === null && !$classProperty->getType()->allowsNull())) {
            $propertyText .= ' = ' . renderValueText($classProperty->getDefaultValue());
        }
        $lineItems[] = $propertyText . ';';
    }
    foreach ($reflectionClass->getMethods() as $classMethod) {
        if ($classMethod->getDeclaringClass()->getName() !== $reflectionClass->getName()) {
            continue;
        }
        // An enum gets `cases()`, `from()` and `tryFrom()` from the engine.
        if ($reflectionClass->isEnum()
            && in_array($classMethod->getName(), ['cases', 'from', 'tryFrom'], true)) {
            continue;
        }
        $modifierItems = Reflection::getModifierNames($classMethod->getModifiers());
        if ($reflectionClass->isInterface()) {
            $modifierItems = array_diff($modifierItems, ['abstract']);
        }
        $tentativeText = $classMethod->hasTentativeReturnType() ? '/** @tentative-return-type */ ' : '';
        $methodText = '    ' . $tentativeText . renderAttributePrefix($classMethod) . implode(' ', $modifierItems)
            . ' function ' . renderSignatureText($classMethod, true);
        $hasBody = !$classMethod->isAbstract() && !$reflectionClass->isInterface();
        $lineItems[] = $methodText . ($hasBody ? ' {}' : ';');
    }
    $lineItems[] = '}';
    return $lineItems;
}

/** The interfaces a class names itself (not those it inherits). */
function collectDirectInterfaceItems(ReflectionClass $reflectionClass): array
{
    $allInterfaceItems = $reflectionClass->getInterfaceNames();
    $inheritedSet = [];
    $parentClass = $reflectionClass->getParentClass();
    if ($parentClass !== false) {
        foreach ($parentClass->getInterfaceNames() as $interfaceName) {
            $inheritedSet[$interfaceName] = true;
        }
    }
    foreach ($allInterfaceItems as $interfaceName) {
        foreach ((new ReflectionClass($interfaceName))->getInterfaceNames() as $innerName) {
            $inheritedSet[$innerName] = true;
        }
    }
    $directItems = [];
    foreach ($allInterfaceItems as $interfaceName) {
        if (!isset($inheritedSet[$interfaceName])) {
            $directItems[] = $interfaceName;
        }
    }
    return $directItems;
}

/** Classes in an order where each comes after the classes it builds on. */
function sortClassItems(array $classNameItems): array
{
    $pendingSet = array_fill_keys($classNameItems, true);
    $sortedItems = [];
    $visitClass = function (string $className) use (&$visitClass, &$pendingSet, &$sortedItems): void {
        if (!isset($pendingSet[$className])) {
            return;
        }
        unset($pendingSet[$className]);
        $reflectionClass = new ReflectionClass($className);
        $parentClass = $reflectionClass->getParentClass();
        if ($parentClass !== false) {
            $visitClass($parentClass->getName());
        }
        foreach ($reflectionClass->getInterfaceNames() as $interfaceName) {
            $visitClass($interfaceName);
        }
        $sortedItems[] = $className;
    };
    foreach ($classNameItems as $className) {
        $visitClass($className);
    }
    return $sortedItems;
}

function runStubCommand(array $argumentItems): int
{
    $extensionItems = [];
    $skipClassSet = [];
    $onlyClassSet = [];
    $skipConstantSet = [];
    $skipPropertySet = [];
    $constantValueMap = [];
    for ($argumentIndex = 1; $argumentIndex < count($argumentItems); $argumentIndex++) {
        if ($argumentItems[$argumentIndex] === '--skip-class') {
            $skipClassSet[strtolower($argumentItems[++$argumentIndex] ?? '')] = true;
            continue;
        }
        if ($argumentItems[$argumentIndex] === '--only-class') {
            $onlyClassSet[strtolower($argumentItems[++$argumentIndex] ?? '')] = true;
            continue;
        }
        if ($argumentItems[$argumentIndex] === '--skip-constant') {
            $skipConstantSet[$argumentItems[++$argumentIndex] ?? ''] = true;
            continue;
        }
        if ($argumentItems[$argumentIndex] === '--skip-property') {
            $skipPropertySet[$argumentItems[++$argumentIndex] ?? ''] = true;
            continue;
        }
        if ($argumentItems[$argumentIndex] === '--constant-value') {
            $memberKey = $argumentItems[++$argumentIndex] ?? '';
            $constantValueMap[$memberKey] = $argumentItems[++$argumentIndex] ?? '';
            continue;
        }
        $extensionItems[] = $argumentItems[$argumentIndex];
    }
    if ($extensionItems === []) {
        fwrite(STDERR, "usage: php8.5 tools/generate_extension_stub.php [--skip-class Name]... [--only-class Name]... [--skip-constant NAME]... [--skip-property Class::name]... [--constant-value Class::NAME value]... extension...\n");
        return 2;
    }
    $globalLineItems = [];
    $namespaceLineMap = [];
    foreach ($extensionItems as $extensionName) {
        $reflectionExtension = new ReflectionExtension($extensionName);
        foreach ($onlyClassSet === [] ? $reflectionExtension->getConstants() : [] as $constantName => $constantValue) {
            // `true`, `false` and `null` are keywords, not constants to declare.
            if (in_array(strtolower($constantName), ['true', 'false', 'null'], true)
                || isset($skipConstantSet[$constantName])) {
                continue;
            }
            $namespaceName = '';
            $shortName = $constantName;
            if (str_contains($constantName, '\\')) {
                $namespaceName = substr($constantName, 0, strrpos($constantName, '\\'));
                $shortName = substr($constantName, strrpos($constantName, '\\') + 1);
            }
            $constantPrefix = '';
            $reflectionConstant = new ReflectionConstant($constantName);
            foreach ($reflectionConstant->getAttributes() as $constantAttribute) {
                $argumentItems = [];
                foreach ($constantAttribute->getArguments() as $argumentName => $argumentValue) {
                    $argumentItems[] = (is_string($argumentName) ? "$argumentName: " : '') . renderValueText($argumentValue);
                }
                $constantPrefix .= '#[\\' . $constantAttribute->getName() . '(' . implode(', ', $argumentItems) . ')] ';
            }
            $namespaceLineMap[$namespaceName][] = $constantPrefix . "const $shortName = " . renderValueText($constantValue) . ';';
        }
        foreach ($onlyClassSet === [] ? $reflectionExtension->getFunctions() : [] as $reflectionFunction) {
            // `exit()` and `clone()` are language constructs the compiler
            // handles; PHP lists them as functions too.
            if (in_array($reflectionFunction->getName(), ['exit', 'die', 'clone'], true)) {
                continue;
            }
            $namespaceName = $reflectionFunction->getNamespaceName();
            $namespaceLineMap[$namespaceName][] = renderAttributePrefix($reflectionFunction)
                . 'function ' . renderSignatureText($reflectionFunction, false) . ' {}';
        }
        $classNameItems = array_values(array_filter(
            array_keys($reflectionExtension->getClasses()),
            fn (string $className): bool => !isset($skipClassSet[strtolower($className)])
                && ($onlyClassSet === [] || isset($onlyClassSet[strtolower($className)]))
        ));
        foreach (sortClassItems($classNameItems) as $className) {
            if (!in_array($className, $classNameItems, true)) {
                continue;
            }
            $reflectionClass = new ReflectionClass($className);
            $namespaceLineMap[$reflectionClass->getNamespaceName()][] = '';
            array_push($namespaceLineMap[$reflectionClass->getNamespaceName()], ...renderClassLines($reflectionClass, $skipPropertySet, $constantValueMap));
        }
    }
    $outputLineItems = [
        '<?php',
        '',
        '// The declarations of PHP ' . PHP_MAJOR_VERSION . '.' . PHP_MINOR_VERSION . "'s "
            . implode(', ', $extensionItems) . ' extension, generated by',
        '// tools/generate_extension_stub.php from PHP\'s own reflection. Generate it',
        '// again rather than editing it.',
    ];
    if ($onlyClassSet !== []) {
        $outputLineItems = [
            '<?php',
            '',
            '// The interfaces PHP ' . PHP_MAJOR_VERSION . '.' . PHP_MINOR_VERSION . "'s engine declares itself (in the "
                . implode(', ', $extensionItems) . ' extension),',
            '// generated by tools/generate_engine_stub.sh from PHP\'s own reflection.',
            '// Generate it again rather than editing it.',
        ];
    }
    ksort($namespaceLineMap);
    foreach ($namespaceLineMap as $namespaceName => $namespaceLineItems) {
        $outputLineItems[] = '';
        $outputLineItems[] = $namespaceName === '' ? 'namespace {' : "namespace $namespaceName {";
        foreach ($namespaceLineItems as $lineText) {
            $outputLineItems[] = $lineText === '' ? '' : '    ' . $lineText;
        }
        $outputLineItems[] = '}';
    }
    echo implode("\n", $outputLineItems), "\n";
    return 0;
}

exit(runStubCommand($argv));
