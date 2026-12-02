<?php

/**
 * Counts every built-in function and class that a set of PHP projects use,
 * so the standard library is written in the order the applications need it.
 *
 * Run it with PHP 8.5 (it reads PHP's own lists of built-in functions and
 * classes, and tokenizes with PHP's own lexer):
 *
 *     php8.5 tools/census_builtin.php [--nphp target/debug/nphp] \
 *         [--output dev-docs/builtin_census.txt] [label=path ...]
 *
 * Without `label=path` arguments it reads the corpus (see
 * dev-docs/00-overview.md): WordPress, Laravel's `vendor/` (without
 * PHPUnit), PHPUnit, and Composer (`composer` on PATH, read as a phar).
 * The order of the labels is the order of implementation: the report lists
 * first what the first project uses, then what only the second adds, and so
 * on.
 *
 * A name counts as used when the code calls it (`strlen(...)`), creates it
 * (`new ArrayObject`), uses it statically (`DateTime::createFromFormat`),
 * extends or implements it, catches it, checks it with `instanceof`, or
 * names it in a type. Names are resolved the way PHP resolves them:
 * `use` imports, the current namespace, and the global fallback that
 * functions (not classes) have.
 *
 * With `--nphp`, each name is also checked with nphp (`function_exists`,
 * `class_exists`, ...) and marked as done or missing.
 */

const DEFAULT_OUTPUT_PATH = __DIR__ . '/../dev-docs/builtin_census.txt';

/** Every built-in function, by lowercase name, with its extension. */
function collectInternalFunctionMap(): array
{
    $functionMap = [];
    foreach (get_defined_functions()['internal'] as $functionName) {
        $functionInfo = new ReflectionFunction($functionName);
        $functionMap[strtolower($functionName)] = [
            'name' => $functionInfo->getName(),
            'extension' => strtolower($functionInfo->getExtensionName() ?: 'core'),
        ];
    }
    return $functionMap;
}

/** Every built-in class, interface, trait and enum, by lowercase name. */
function collectInternalClassMap(): array
{
    $classMap = [];
    $declaredNameItems = array_merge(
        get_declared_classes(),
        get_declared_interfaces(),
        get_declared_traits()
    );
    foreach ($declaredNameItems as $className) {
        $classInfo = new ReflectionClass($className);
        if (!$classInfo->isInternal()) {
            continue;
        }
        $classMap[strtolower($className)] = [
            'name' => $classInfo->getName(),
            'extension' => strtolower($classInfo->getExtensionName() ?: 'core'),
        ];
    }
    return $classMap;
}

/** The `.php` files under a directory (or inside a phar), sorted. */
function collectSourcePathItems(string $rootPath): array
{
    if (is_file($rootPath) && !str_ends_with($rootPath, '.php')) {
        // PHP opens a phar by path only when its name ends in `.phar`.
        $pharCopyPath = sys_get_temp_dir() . '/census-' . getmypid() . '.phar';
        copy($rootPath, $pharCopyPath);
        register_shutdown_function('unlink', $pharCopyPath);
        $rootPath = "phar://$pharCopyPath/";
    }
    if (is_file($rootPath)) {
        return [$rootPath];
    }
    $pathItems = [];
    $fileIterator = new RecursiveIteratorIterator(
        new RecursiveDirectoryIterator($rootPath, FilesystemIterator::SKIP_DOTS)
    );
    foreach ($fileIterator as $fileInfo) {
        if ($fileInfo->isFile() && str_ends_with($fileInfo->getFilename(), '.php')) {
            $pathItems[] = $fileInfo->getPathname();
        }
    }
    sort($pathItems);
    return $pathItems;
}

/**
 * Counts the built-in names one file uses into `$usageCountMap`
 * (`function:strlen` => 3, `class:arrayobject` => 1).
 */
function countFileUsage(
    string $sourceText,
    array $functionMap,
    array $classMap,
    array &$usageCountMap
): void {
    try {
        $tokenItems = token_get_all($sourceText);
    } catch (ParseError) {
        return;
    }
    $significantItems = [];
    foreach ($tokenItems as $tokenItem) {
        if (is_array($tokenItem)
            && in_array($tokenItem[0], [T_WHITESPACE, T_COMMENT, T_DOC_COMMENT], true)) {
            continue;
        }
        $significantItems[] = $tokenItem;
    }
    $currentNamespace = '';
    $classImportMap = [];
    $functionImportMap = [];
    $tokenCount = count($significantItems);
    for ($tokenIndex = 0; $tokenIndex < $tokenCount; $tokenIndex++) {
        $tokenItem = $significantItems[$tokenIndex];
        if (!is_array($tokenItem)) {
            continue;
        }
        [$tokenKind, $tokenText] = $tokenItem;
        if ($tokenKind === T_NAMESPACE) {
            $nextToken = $significantItems[$tokenIndex + 1] ?? null;
            if (is_array($nextToken)
                && in_array($nextToken[0], [T_STRING, T_NAME_QUALIFIED], true)) {
                $currentNamespace = $nextToken[1];
                $classImportMap = [];
                $functionImportMap = [];
            } elseif ($nextToken === '{' || $nextToken === ';') {
                $currentNamespace = '';
            }
            continue;
        }
        if ($tokenKind === T_USE && readUseStatement(
            $significantItems,
            $tokenIndex,
            $classImportMap,
            $functionImportMap
        )) {
            continue;
        }
        if (!in_array($tokenKind, [T_STRING, T_NAME_QUALIFIED, T_NAME_FULLY_QUALIFIED], true)) {
            continue;
        }
        $previousToken = $significantItems[$tokenIndex - 1] ?? null;
        $nextToken = $significantItems[$tokenIndex + 1] ?? null;
        $previousKind = is_array($previousToken) ? $previousToken[0] : $previousToken;
        if (in_array($previousKind, [
            T_OBJECT_OPERATOR, T_NULLSAFE_OBJECT_OPERATOR, T_DOUBLE_COLON,
            T_FUNCTION, T_CONST, T_CLASS, T_INTERFACE, T_TRAIT, T_ENUM, T_GOTO,
            T_AS, T_INSTEADOF, T_CASE,
        ], true)) {
            continue;
        }
        if ($nextToken === '(' && $previousKind !== T_NEW && $previousKind !== T_ATTRIBUTE) {
            $functionName = resolveFunctionName(
                $tokenKind,
                $tokenText,
                $currentNamespace,
                $functionImportMap,
                $functionMap
            );
            if ($functionName !== null) {
                $usageCountMap['function:' . $functionName] =
                    ($usageCountMap['function:' . $functionName] ?? 0) + 1;
            }
            continue;
        }
        $className = resolveClassName($tokenKind, $tokenText, $currentNamespace, $classImportMap);
        if (isset($classMap[$className])) {
            $usageCountMap['class:' . $className] = ($usageCountMap['class:' . $className] ?? 0) + 1;
        }
    }
}

/**
 * Reads a top-level `use` statement into the import maps and moves
 * `$tokenIndex` past it. Returns false for a closure's `use (...)` and a
 * trait's `use`, which import nothing.
 */
function readUseStatement(
    array $significantItems,
    int &$tokenIndex,
    array &$classImportMap,
    array &$functionImportMap
): bool {
    $nextToken = $significantItems[$tokenIndex + 1] ?? null;
    if ($nextToken === '(') {
        return false;
    }
    $importKind = 'class';
    $scanIndex = $tokenIndex + 1;
    if (is_array($nextToken) && $nextToken[0] === T_FUNCTION) {
        $importKind = 'function';
        $scanIndex++;
    } elseif (is_array($nextToken) && $nextToken[0] === T_CONST) {
        $importKind = 'const';
        $scanIndex++;
    }
    $groupPrefix = '';
    $currentName = '';
    $aliasName = null;
    $isAlias = false;
    $storeImport = function () use (
        &$currentName, &$aliasName, &$groupPrefix, &$importKind,
        &$classImportMap, &$functionImportMap
    ): void {
        if ($currentName === '') {
            return;
        }
        $fullName = ltrim($groupPrefix . $currentName, '\\');
        $shortName = $aliasName ?? substr($fullName, (int) strrpos('\\' . $fullName, '\\'));
        if ($importKind === 'function') {
            $functionImportMap[strtolower($shortName)] = strtolower($fullName);
        } elseif ($importKind === 'class') {
            $classImportMap[strtolower($shortName)] = strtolower($fullName);
        }
        $currentName = '';
        $aliasName = null;
    };
    $tokenCount = count($significantItems);
    for (; $scanIndex < $tokenCount; $scanIndex++) {
        $scanToken = $significantItems[$scanIndex];
        if ($scanToken === ';') {
            $storeImport();
            $tokenIndex = $scanIndex;
            return true;
        }
        if ($scanToken === '{') {
            $groupPrefix = $currentName;
            $currentName = '';
            continue;
        }
        if ($scanToken === ',' || $scanToken === '}') {
            $storeImport();
            $isAlias = false;
            continue;
        }
        if (!is_array($scanToken)) {
            return false;
        }
        if ($scanToken[0] === T_AS) {
            $isAlias = true;
            continue;
        }
        if ($scanToken[0] === T_FUNCTION) {
            $importKind = 'function';
            continue;
        }
        if ($scanToken[0] === T_CONST) {
            $importKind = 'const';
            continue;
        }
        if ($isAlias) {
            $aliasName = $scanToken[1];
        } else {
            $currentName .= $scanToken[1];
        }
    }
    return false;
}

/** The built-in function a call names, or null for a user function. */
function resolveFunctionName(
    int $tokenKind,
    string $tokenText,
    string $currentNamespace,
    array $functionImportMap,
    array $functionMap
): ?string {
    $lowerText = strtolower($tokenText);
    if ($tokenKind === T_NAME_FULLY_QUALIFIED) {
        $lowerText = ltrim($lowerText, '\\');
        return isset($functionMap[$lowerText]) ? $lowerText : null;
    }
    if ($tokenKind === T_NAME_QUALIFIED) {
        return null;
    }
    if (isset($functionImportMap[$lowerText])) {
        $importedName = $functionImportMap[$lowerText];
        return isset($functionMap[$importedName]) ? $importedName : null;
    }
    // An unqualified call falls back to the global function.
    return isset($functionMap[$lowerText]) ? $lowerText : null;
}

/** The lowercase full name of a class reference. */
function resolveClassName(
    int $tokenKind,
    string $tokenText,
    string $currentNamespace,
    array $classImportMap
): string {
    $lowerText = strtolower($tokenText);
    if ($tokenKind === T_NAME_FULLY_QUALIFIED) {
        return ltrim($lowerText, '\\');
    }
    $firstPart = strtolower(explode('\\', $tokenText)[0]);
    if (isset($classImportMap[$firstPart])) {
        $restText = substr($lowerText, strlen($firstPart));
        return $classImportMap[$firstPart] . $restText;
    }
    if ($currentNamespace === '') {
        return $lowerText;
    }
    return strtolower($currentNamespace) . '\\' . $lowerText;
}

/** Which of the names nphp has: `function:strlen` => true. */
function checkNphpSupport(string $nphpPath, array $usageKeyItems, array $classMap): array
{
    $checkLineItems = ['<?php'];
    foreach ($usageKeyItems as $usageKey) {
        [$usageKind, $usageName] = explode(':', $usageKey, 2);
        $checkCall = match (true) {
            $usageKind === 'function' => "function_exists('$usageName')",
            default => "class_exists('$usageName', false) || interface_exists('$usageName', false)"
                . " || trait_exists('$usageName', false)",
        };
        $checkLineItems[] = "echo ($checkCall) ? \"1\\n\" : \"0\\n\";";
    }
    $scriptPath = tempnam(sys_get_temp_dir(), 'census');
    file_put_contents($scriptPath, implode("\n", $checkLineItems) . "\n");
    $outputText = shell_exec(escapeshellarg($nphpPath) . ' run ' . escapeshellarg($scriptPath) . ' 2>/dev/null');
    unlink($scriptPath);
    $answerItems = explode("\n", trim((string) $outputText));
    $supportMap = [];
    foreach ($usageKeyItems as $usageIndex => $usageKey) {
        $supportMap[$usageKey] = ($answerItems[$usageIndex] ?? '0') === '1';
    }
    return $supportMap;
}

/** The report: one section per project, in implementation order. */
function renderCensusReport(
    array $projectItems,
    array $projectUsageMap,
    array $functionMap,
    array $classMap,
    ?array $supportMap
): string {
    $reportLineItems = [
        '# Built-in functions and classes used by the target applications',
        '#',
        '# Generated by tools/census_builtin.php with PHP ' . PHP_VERSION . '. Each',
        '# section lists what that project uses and the projects before it',
        '# do not, most used first. Implement in this order.',
        '#',
        '# Columns: uses, kind, name, extension'
            . ($supportMap === null ? '' : ', nphp (done or missing)'),
    ];
    $seenKeySet = [];
    $totalCount = 0;
    $doneCount = 0;
    foreach ($projectItems as [$projectLabel, $projectPath, $fileCount]) {
        $usageCountMap = $projectUsageMap[$projectLabel];
        $newUsageMap = array_diff_key($usageCountMap, $seenKeySet);
        uksort($newUsageMap, function (string $leftKey, string $rightKey) use ($newUsageMap): int {
            return [$newUsageMap[$rightKey], $leftKey] <=> [$newUsageMap[$leftKey], $rightKey];
        });
        $reportLineItems[] = '';
        $reportLineItems[] = sprintf(
            '## %s (%s, %d files): %d names, %d new',
            $projectLabel,
            $projectPath,
            $fileCount,
            count($usageCountMap),
            count($newUsageMap)
        );
        foreach ($newUsageMap as $usageKey => $usageCount) {
            [$usageKind, $usageName] = explode(':', $usageKey, 2);
            $nameInfo = $usageKind === 'function' ? $functionMap[$usageName] : $classMap[$usageName];
            $lineText = sprintf(
                '%7d  %-8s  %-40s  %s',
                $usageCount,
                $usageKind,
                $nameInfo['name'],
                $nameInfo['extension']
            );
            if ($supportMap !== null) {
                $lineText = sprintf('%-75s  %s', $lineText, $supportMap[$usageKey] ? 'done' : 'missing');
                $doneCount += $supportMap[$usageKey] ? 1 : 0;
            }
            $reportLineItems[] = rtrim($lineText);
            $seenKeySet[$usageKey] = true;
            $totalCount++;
        }
    }
    $reportLineItems[] = '';
    $summaryText = "# Total: $totalCount names";
    if ($supportMap !== null) {
        $summaryText .= ", $doneCount done in nphp, " . ($totalCount - $doneCount) . ' missing';
    }
    $reportLineItems[] = $summaryText;
    return implode("\n", $reportLineItems) . "\n";
}

function runCensusCommand(array $argumentItems): int
{
    $nphpPath = null;
    $outputPath = DEFAULT_OUTPUT_PATH;
    $projectItems = [];
    for ($argumentIndex = 1; $argumentIndex < count($argumentItems); $argumentIndex++) {
        $argumentText = $argumentItems[$argumentIndex];
        if ($argumentText === '--nphp') {
            $nphpPath = $argumentItems[++$argumentIndex] ?? null;
        } elseif ($argumentText === '--output') {
            $outputPath = $argumentItems[++$argumentIndex] ?? DEFAULT_OUTPUT_PATH;
            if (!str_starts_with($outputPath, '/')) {
                $outputPath = getcwd() . '/' . $outputPath;
            }
        } elseif (str_contains($argumentText, '=')) {
            [$projectLabel, $projectPath] = explode('=', $argumentText, 2);
            $projectItems[] = [$projectLabel, realpath($projectPath) ?: $projectPath];
        } else {
            fwrite(STDERR, "usage: php8.5 tools/census_builtin.php [--nphp PATH] [--output PATH] [label=path ...]\n");
            return 2;
        }
    }
    $repositoryPath = dirname(__DIR__);
    $corpusPath = 'corpus';
    chdir($repositoryPath);
    if ($projectItems === []) {
        $projectItems = [
            ['wordpress', "$corpusPath/wordpress"],
            ['laravel', "$corpusPath/laravel/vendor"],
            ['phpunit', "$corpusPath/laravel/vendor/phpunit"],
        ];
        $composerPath = trim((string) shell_exec('command -v composer 2>/dev/null'));
        if ($composerPath !== '') {
            $projectItems[] = ['composer', $composerPath];
        }
    }
    $functionMap = collectInternalFunctionMap();
    $classMap = collectInternalClassMap();
    $projectUsageMap = [];
    $phpunitPath = realpath("$corpusPath/laravel/vendor/phpunit");
    foreach ($projectItems as $projectIndex => [$projectLabel, $projectPath]) {
        if (!file_exists($projectPath)) {
            fwrite(STDERR, "census: $projectPath not found (see dev-docs/00-overview.md, Real-world corpus)\n");
            return 1;
        }
        $usageCountMap = [];
        $pathItems = collectSourcePathItems($projectPath);
        // Laravel's own count leaves PHPUnit out: it has its own section.
        if ($projectLabel === 'laravel' && $phpunitPath !== false) {
            $pathItems = array_values(array_filter(
                $pathItems,
                fn (string $sourcePath): bool => !str_starts_with(realpath($sourcePath), $phpunitPath . '/')
            ));
        }
        foreach ($pathItems as $sourcePath) {
            $sourceText = @file_get_contents($sourcePath);
            if ($sourceText !== false) {
                countFileUsage($sourceText, $functionMap, $classMap, $usageCountMap);
            }
        }
        $projectUsageMap[$projectLabel] = $usageCountMap;
        $projectItems[$projectIndex][2] = count($pathItems);
    }
    $supportMap = null;
    if ($nphpPath !== null) {
        $allKeyItems = [];
        foreach ($projectUsageMap as $usageCountMap) {
            $allKeyItems += array_fill_keys(array_keys($usageCountMap), true);
        }
        $supportMap = checkNphpSupport($nphpPath, array_keys($allKeyItems), $classMap);
    }
    file_put_contents(
        $outputPath,
        renderCensusReport($projectItems, $projectUsageMap, $functionMap, $classMap, $supportMap)
    );
    fwrite(STDERR, "census: wrote $outputPath\n");
    return 0;
}

exit(runCensusCommand($argv));
