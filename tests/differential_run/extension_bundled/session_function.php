<?php
// PHP's own sessions with the files handler: starting, writing, reading
// back, the serializers, ids, the INI settings and their warnings, and
// the warnings once headers are sent. Session ids are random, so only
// their length is printed; the save path is a temporary directory.

function showResult(callable $sessionCall): void
{
    try {
        var_dump($sessionCall());
    } catch (Throwable $caughtError) {
        echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
    }
}

// Output stays in the buffer: headers aren't sent yet.
ob_start();
$saveDir = sys_get_temp_dir() . '/nphp_session_function_' . getmypid();
@mkdir($saveDir);
session_save_path($saveDir);
var_dump(session_save_path() === $saveDir, session_status(), session_module_name());
var_dump(session_get_cookie_params(), session_cache_limiter(), session_cache_expire());

var_dump(session_start(), session_status(), strlen(session_id()));
$_SESSION['count'] = 1;
$_SESSION['list'] = [1, 'x' => new ArrayObject([2])];
$_SESSION['same'] = $_SESSION['list'];
var_dump(session_encode());
$firstId = session_id();
var_dump(session_write_close(), session_status());
var_dump(file_get_contents("$saveDir/sess_$firstId"));

// The data comes back, and read_and_close closes at once.
session_id($firstId);
var_dump(session_start(['read_and_close' => true]), $_SESSION, session_status());
var_dump(session_start(['read_and_close' => '1', 'cache_limiter' => 'private']), session_status());
showResult(fn () => session_start(['read_and_close' => 'abc']));
showResult(fn () => session_start(['gc_divisor' => []]));
showResult(fn () => session_start([5 => 'x']));
var_dump(session_start(['no_such_option' => 1]), session_status());
session_write_close();

// session_decode(), session_reset(), session_unset(), session_abort().
session_start();
var_dump(session_decode('extra|s:3:"abc";'), $_SESSION['extra']);
$_SESSION['count'] = 99;
var_dump(session_reset(), $_SESSION['count']);
var_dump(session_unset(), $_SESSION);
var_dump(session_abort(), session_status(), session_abort(), session_unset());
var_dump(session_decode('x|i:1;'));
session_start();
var_dump(session_decode('broken'), session_status(), $_SESSION);
session_start();
var_dump(session_decode('broken|i:'), session_status());

// Other serializers.
foreach (['php_binary', 'php_serialize', 'php'] as $serializerName) {
    ini_set('session.serialize_handler', $serializerName);
    session_start();
    $_SESSION = ['name' => 'value', 7 => 'seven', 'list' => [1, 2]];
    var_dump(bin2hex(session_encode()));
    var_dump(session_decode(session_encode()), $_SESSION);
    var_dump(session_decode($serializerName === 'php' ? '5|i:5;' : "\x015i:5;"), $_SESSION);
    session_destroy();
}
session_start();
$_SESSION['a|b'] = 1;
var_dump(session_encode());
$_SESSION = [];
var_dump(session_encode());
session_destroy();

// A function that uses $_SESSION sees the session's array.
function addEntry(): void
{
    $_SESSION['from_function'] = true;
}
session_start();
addEntry();
var_dump($_SESSION);
var_dump(session_destroy(), session_destroy(), file_exists("$saveDir/sess_$firstId"));

// Ids.
showResult(fn () => strlen(session_create_id()));
showResult(fn () => substr(session_create_id('prefix-'), 0, 7));
showResult(fn () => session_create_id('bad prefix'));
showResult(fn () => session_create_id("nul\0byte"));
showResult(fn () => session_create_id(str_repeat('a', 257)));
session_id('custom-id,1');
session_start();
var_dump(session_id(), SID);
showResult(fn () => session_id('other'));
$oldId = session_id();
var_dump(session_regenerate_id(), session_id() !== $oldId, strlen(session_id()));
var_dump(file_exists("$saveDir/sess_$oldId"));
var_dump(session_regenerate_id(true), file_exists("$saveDir/sess_$oldId"));
session_destroy();
ini_set('session.use_strict_mode', 1);
session_id('unknown-id');
session_start();
var_dump(session_id() !== 'unknown-id');
session_destroy();
ini_set('session.use_strict_mode', 0);
var_dump(session_regenerate_id());
ini_set('session.sid_bits_per_character', 6);
ini_set('session.sid_length', 48);
var_dump(strlen(session_create_id()));
ini_restore('session.sid_bits_per_character');
ini_restore('session.sid_length');

// Settings and their checks.
var_dump(session_name(), session_name('OTHERNAME'), session_name());
showResult(fn () => session_name('123'));
showResult(fn () => session_name("a\0b"));
showResult(fn () => session_module_name('user'));
showResult(fn () => session_module_name('missing'));
showResult(fn () => session_module_name('files'));
showResult(fn () => session_save_path("a\0b"));
var_dump(session_cache_limiter('public'), session_cache_limiter());
var_dump(session_cache_expire(30), session_cache_expire());
var_dump(session_set_cookie_params(100, '/path', 'example.com', true, true));
var_dump(session_get_cookie_params());
var_dump(session_set_cookie_params(['lifetime' => '5', 'samesite' => 'Strict', 'zzz' => 1, 3 => 1]));
var_dump(session_get_cookie_params());
showResult(fn () => session_set_cookie_params([]));
showResult(fn () => session_set_cookie_params(['lifetime' => 1], '/'));
showResult(fn () => session_set_cookie_params(-1));
foreach ([
    ['session.gc_divisor', '0'],
    ['session.gc_probability', '-1'],
    ['session.gc_maxlifetime', 'zz'],
    ['session.cookie_lifetime', '-5'],
    ['session.save_handler', 'user'],
    ['session.save_handler', 'nothing'],
    ['session.serialize_handler', 'nothing'],
    ['session.name', ''],
    ['session.sid_length', '20'],
    ['session.sid_length', '32'],
    ['session.sid_bits_per_character', '7'],
    ['session.use_only_cookies', '0'],
    ['session.use_trans_sid', '1'],
    ['session.referer_check', 'example'],
    ['session.auto_start', '1'],
    ['session.lazy_write', '0'],
] as [$settingName, $settingValue]) {
    showResult(fn () => ini_set($settingName, $settingValue));
}
// URLs carrying the id (use_trans_sid) aren't rewritten: keep them off.
ini_restore('session.use_only_cookies');
ini_restore('session.use_trans_sid');
ini_restore('session.referer_check');

// While a session is active, settings can't change.
session_start();
showResult(fn () => ini_set('session.name', 'X'));
showResult(fn () => session_name('X'));
showResult(fn () => session_save_path('/tmp'));
showResult(fn () => session_cache_limiter('nocache'));
showResult(fn () => session_cache_expire(1));
showResult(fn () => session_set_cookie_params(1));
showResult(fn () => session_start());
var_dump(session_gc());
session_write_close();
showResult(fn () => session_gc());
showResult(fn () => session_regenerate_id());

// Once output is sent, headers are too.
ob_end_flush();
showResult(fn () => session_start());
showResult(fn () => ini_set('session.name', 'Y'));
showResult(fn () => session_id('abc'));
showResult(fn () => session_set_cookie_params(1));
ini_set('session.use_cookies', 0);
showResult(fn () => session_set_cookie_params(1));
showResult(fn () => session_id('abc'));
var_dump(session_start(), session_status());
$_SESSION['late'] = 1;
session_write_close();

foreach (glob("$saveDir/sess_*") as $sessionFile) {
    unlink($sessionFile);
}
rmdir($saveDir);
