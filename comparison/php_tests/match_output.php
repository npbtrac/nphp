<?php
// Whether an output matches a test's --EXPECTF-- or --EXPECTREGEX--
// (epic 17, story 1), as PHP's own runner (run-tests.php) judges it: with
// PHP's regular expressions, which nphp's runner has none of. Both texts
// come trimmed, with "\n" for every line end. Run with `php -n`:
//
//   php -n match_output.php EXPECTF|EXPECTREGEX <wanted file> <output file>
//
// Exits with 0 when the output matches, 1 when it doesn't.

// An --EXPECTF-- as a regular expression: the text between two %r is
// one already, the rest is quoted, then each %-word stands for what it
// matches.
function convert_wanted_text(string $wanted_text): string
{
    $pattern_text = '';
    $start_offset = 0;
    $text_length = strlen($wanted_text);
    while ($start_offset < $text_length) {
        $open_offset = strpos($wanted_text, '%r', $start_offset);
        $close_offset = $open_offset === false ? false : strpos($wanted_text, '%r', $open_offset + 2);
        if ($open_offset === false || $close_offset === false) {
            $open_offset = $close_offset = $text_length;
        }
        $pattern_text .= preg_quote(substr($wanted_text, $start_offset, $open_offset - $start_offset), '/');
        if ($close_offset > $open_offset) {
            $pattern_text .= '(' . substr($wanted_text, $open_offset + 2, $close_offset - $open_offset - 2) . ')';
        }
        $start_offset = $close_offset + 2;
    }
    return strtr($pattern_text, [
        '%e' => preg_quote(DIRECTORY_SEPARATOR, '/'),
        '%s' => '[^\r\n]+',
        '%S' => '[^\r\n]*',
        '%a' => '.+?',
        '%A' => '.*?',
        '%w' => '\s*',
        '%i' => '[+-]?\d+',
        '%d' => '\d+',
        '%x' => '[0-9a-fA-F]+',
        '%f' => '[+-]?(?:\d+|(?=\.\d))(?:\.\d+)?(?:[Ee][+-]?\d+)?',
        '%c' => '.',
        '%0' => '\x00',
    ]);
}

[, $wanted_kind, $wanted_path, $output_path] = $argv;
$wanted_text = file_get_contents($wanted_path);
$pattern_text = $wanted_kind === 'EXPECTF' ? convert_wanted_text($wanted_text) : $wanted_text;
exit(@preg_match('/^' . $pattern_text . '$/s', file_get_contents($output_path)) === 1 ? 0 : 1);
