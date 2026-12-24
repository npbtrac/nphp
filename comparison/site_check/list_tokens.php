<?php

/*
 * What PHP's own tokenizer makes of files, for
 * crates/nphp/tests/site_token_test.rs:
 *
 *     php -n list_tokens.php <list of paths> [all]
 *
 * prints a line for each path of the list, one a line: how many tokens
 * token_get_all() gives, a hash of their names and lengths, and whether
 * PHP's parser takes the file (1), its grammar refuses it (0), or only a
 * rule beside the grammar does, such as two "public" (2). With "all" it
 * prints the tokens themselves, one a line. No file is run.
 */

error_reporting(0);
ini_set('memory_limit', '-1');

$showsAll = ($argv[2] ?? '') === 'all';
foreach (file($argv[1], FILE_IGNORE_NEW_LINES) as $filePath) {
    $fileCode = file_get_contents($filePath);
    $tokenCount = 0;
    $hashState = hash_init('fnv1a64');
    foreach (token_get_all($fileCode) as $sourceToken) {
        $tokenLine = is_array($sourceToken)
            ? token_name($sourceToken[0]) . ' ' . strlen($sourceToken[1]) . "\n"
            : $sourceToken . ' ' . strlen($sourceToken) . "\n";
        if ($showsAll) {
            echo $tokenLine;
        }
        hash_update($hashState, $tokenLine);
        $tokenCount++;
    }
    try {
        // As when PHP runs the file: a first line with #! is left out.
        token_get_all(preg_replace('/^#!.*\n/', '', $fileCode), TOKEN_PARSE);
        $parserAnswer = 1;
    } catch (ParseError) {
        $parserAnswer = 0;
    } catch (CompileError) {
        $parserAnswer = 2;
    }
    if (!$showsAll) {
        echo $tokenCount, ' ', hash_final($hashState), ' ', $parserAnswer, "\n";
    }
}
