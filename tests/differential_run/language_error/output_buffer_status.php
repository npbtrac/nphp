<?php
// Output buffers: ob_get_status() and ob_list_handlers(), the flags of
// ob_start() (a buffer without a flag can't be cleaned, flushed or
// removed), chunk_size, and what a callback's return value means.

function show_status_items(array $status_items): void {
    foreach ($status_items as $status_entry) {
        $status_entry['name'] = str_replace(__FILE__, 'FILE', $status_entry['name']);
        fwrite(STDOUT, json_encode($status_entry) . "\n");
    }
}

class HandlerHolder {
    public function handle_text($text_value) { return $text_value; }
    public static function handle_static($text_value) { return $text_value; }
    public function __invoke($text_value) { return $text_value; }
}

var_dump(ob_get_status(), ob_get_status(true), ob_list_handlers());

// Names and sizes.
$closure_handler = function ($text_value) { return $text_value; };
ob_start($closure_handler);
ob_start([new HandlerHolder(), 'handle_text']);
ob_start('HandlerHolder::handle_static');
ob_start([HandlerHolder::class, 'handle_static'], 10);
ob_start(new HandlerHolder(), 5000);
ob_start(trim(...));
ob_start(null, 1);
echo str_repeat("y", 20000);
$status_items = ob_get_status(true);
$top_status = ob_get_status();
$handler_items = ob_list_handlers();
while (ob_get_level()) {
    ob_end_clean();
}
show_status_items($status_items);
show_status_items([$top_status]);
echo str_replace(__FILE__, 'FILE', implode(", ", $handler_items)), "\n";

// chunk_size: the callback runs as soon as the buffer holds that much.
ob_start(function ($chunk_text, $phase_value) {
    fwrite(STDOUT, "[" . $chunk_text . "|" . $phase_value . "]");
    return '';
}, 3);
echo "a";
fwrite(STDOUT, "<direct>");
echo "bcd";
fwrite(STDOUT, "<direct>");
echo "";
ob_end_flush();
echo "\n";

// Return values: true, null and '' eat the output; false sends it as it
// is and disables the callback.
foreach (['true' => true, 'false' => false, 'null' => null, 'int' => 5, 'empty' => ''] as $return_label => $return_value) {
    $call_count = 0;
    ob_start(function ($text_value, $phase_value) use ($return_value, &$call_count) {
        $call_count++;
        return $return_value;
    });
    echo "[a]";
    ob_flush();
    echo "[b]";
    $buffer_status = ob_get_status();
    ob_end_flush();
    echo " <- $return_label calls=$call_count flags={$buffer_status['flags']}\n";
}

// Each ability flag on its own.
function mark_phase($text_value, $phase_value) {
    return "<$phase_value:" . $text_value . ">";
}
foreach ([PHP_OUTPUT_HANDLER_CLEANABLE, PHP_OUTPUT_HANDLER_FLUSHABLE, PHP_OUTPUT_HANDLER_REMOVABLE | PHP_OUTPUT_HANDLER_CLEANABLE] as $flag_value) {
    foreach (['ob_flush', 'ob_clean', 'ob_end_flush', 'ob_end_clean', 'ob_get_flush', 'ob_get_clean'] as $function_name) {
        ob_start('mark_phase', 0, $flag_value);
        echo "x";
        $call_result = @$function_name();
        $last_error = error_get_last()['message'] ?? '-';
        error_clear_last();
        $buffer_status = ob_get_status();
        // Only a removable buffer can go; the others are flushed at the end.
        $level_before = ob_get_level();
        fwrite(STDOUT, "$flag_value $function_name => " . var_export($call_result, true)
            . " level=$level_before $last_error flags=" . ($buffer_status['flags'] ?? '-') . "\n");
        if ($level_before > 0 && ($buffer_status['flags'] & PHP_OUTPUT_HANDLER_REMOVABLE)) {
            ob_end_clean();
        }
        if (ob_get_level() > 0) {
            fwrite(STDOUT, "kept until the end\n");
            break 2;
        }
    }
}
echo "inside the kept buffer\n";

// A callback that throws is disabled: its content, and what is written
// after, pass on unchanged.
ob_start(function (string $bufferText) {
    throw new RuntimeException('stop at ' . strlen($bufferText));
}, 8);
try {
    echo "0123456789";
    echo "abcdefghij";
} catch (RuntimeException $e) {
    $caughtText = $e->getMessage();
}
echo "after";
var_dump(ob_get_status()['flags']);
ob_end_clean();
var_dump($caughtText ?? null);
